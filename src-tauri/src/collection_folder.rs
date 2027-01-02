//! A collection as a real folder, to bring all its clips into an editor at once: links to
//! the same files (hard links, no extra space), next to the clips they link to. Its name
//! starts with a dot, so nothing that looks for clips, here or on the NAS, lists them twice.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const DIR: &str = ".hindsight-collections";

/// What we made for one collection, kept beside its folder (`.<id>.json`): only these
/// files are ever removed, never something you saved in the folder.
#[derive(Serialize, Deserialize, Default)]
struct Made {
    folder: String,
    /// File name → it had to be copied (its clip is on another drive)
    files: BTreeMap<String, bool>,
}

#[derive(Serialize, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub path: String,
    pub copied: usize,
    pub failed: usize,
}

fn note_of(root: &Path, id: &str) -> PathBuf {
    root.join(DIR).join(format!(".{id}.json"))
}

fn made(note: &Path) -> Made {
    fs::read(note).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn same(a: &Path, b: &Path) -> bool {
    let of = |p: &Path| fs::metadata(p).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
    of(a).is_some_and(|x| of(b) == Some(x))
}

/// Links `from` as `to`, or copies it when they're on different drives. Ok(true): copied.
fn put(from: &Path, to: &Path) -> std::io::Result<bool> {
    let part = to.with_file_name(format!(".{}.part", to.file_name().unwrap_or_default().to_string_lossy()));
    let _ = fs::remove_file(&part);
    let copied = fs::hard_link(from, &part).is_err();
    let done = if copied { fs::copy(from, &part).map(|_| ()) } else { Ok(()) }.and_then(|()| fs::rename(&part, to));
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done.map(|()| copied)
}

/// Makes the collection's folder in `root` match it. `keep`: its clips' names in lower case,
/// with those that can't be found right now: their links stay.
fn sync(root: &Path, id: &str, name: &str, keep: &[String], clips: &[PathBuf]) -> Result<Opened, String> {
    let note = note_of(root, id);
    let base = root.join(DIR);
    fs::create_dir_all(&base).map_err(|e| format!("Couldn't make the collection's folder: {e}"))?;
    let mut was = made(&note);
    // Its own folder, also when another collection has the same name.
    let wanted = crate::games::folder_name(name);
    let free = (1..).map(|n| if n == 1 { wanted.clone() } else { format!("{wanted} ({n})") }).find(|f| *f == was.folder || !base.join(f).exists()).unwrap_or_default();
    // Renamed collection: the folder too, unless a program has it open.
    if was.folder.is_empty() || !base.join(&was.folder).exists() || fs::rename(base.join(&was.folder), base.join(&free)).is_ok() {
        was.folder = free;
    }
    let dir = base.join(&was.folder);
    fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make the collection's folder: {e}"))?;
    let save = |m: &Made| serde_json::to_vec(m).map_err(|e| e.to_string()).and_then(|b| fs::write(&note, b).map_err(|e| e.to_string()));
    save(&was)?;
    was.files.retain(|f, _| keep.contains(&f.to_lowercase()) || (fs::remove_file(dir.join(f)).is_err() && dir.join(f).exists()));
    let mut out = Opened { path: dir.to_string_lossy().into_owned(), ..Default::default() };
    for clip in clips {
        let Some(f) = clip.file_name().map(|f| f.to_string_lossy().into_owned()) else { continue };
        let to = dir.join(&f);
        let ours = was.files.get(&f).copied();
        // A copy is made a link once its clip is on this drive.
        if same(clip, &to) && (ours == Some(false) || ours == Some(true) && !clip.starts_with(root)) {
            continue;
        }
        if ours.is_none() && to.exists() {
            out.failed += 1; // something of yours with that name
            continue;
        }
        match put(clip, &to) {
            Ok(copied) => {
                out.copied += copied as usize;
                was.files.insert(f, copied);
            }
            Err(_) => out.failed += 1,
        }
    }
    save(&was)?;
    Ok(out)
}

/// Removes what we made for a collection; its folder stays if you saved something in it.
fn clear(root: &Path, id: &str) {
    let note = note_of(root, id);
    let mut was = made(&note);
    if was.folder.is_empty() {
        return;
    }
    let dir = root.join(DIR).join(&was.folder);
    was.files.retain(|f, _| fs::remove_file(dir.join(f)).is_err() && dir.join(f).exists());
    let _ = fs::remove_dir(&dir); // only succeeds when empty
    if was.files.is_empty() {
        let _ = fs::remove_file(&note);
    } else if let Ok(b) = serde_json::to_vec(&was) {
        let _ = fs::write(&note, b);
    }
}

/// The collection's folder, up to date. On the NAS when any of its clips is there, else in
/// the clips folder. No `keep`: the collection was deleted, and what was made for it goes.
pub fn open(clips_dir: &str, nas_dir: &str, id: &str, name: &str, keep: &[String], paths: &[String]) -> Result<Opened, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("That collection can't be opened as a folder.".into());
    }
    let (here, nas) = (Path::new(clips_dir), Path::new(nas_dir));
    if keep.is_empty() {
        clear(here, id);
        if !nas_dir.is_empty() {
            clear(nas, id);
        }
        return Ok(Opened::default());
    }
    // A clip on this PC that's on the NAS too: that one.
    let on_nas: Vec<Option<PathBuf>> = paths
        .iter()
        .map(|p| match nas_dir.is_empty() {
            true => None,
            false if crate::nas::rel_on_nas(nas_dir, p).is_some() => Some(PathBuf::from(p)),
            false => crate::library::rel_in(here, p).map(|rel| nas.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR))).filter(|n| n.is_file()),
        })
        .collect();
    let root = if on_nas.iter().any(Option::is_some) { nas } else { here };
    let clips: Vec<PathBuf> = paths.iter().zip(on_nas).map(|(p, n)| n.unwrap_or_else(|| PathBuf::from(p))).collect();
    let out = sync(root, id, name, keep, &clips)?;
    if root == nas {
        clear(here, id); // made before its clips went to the NAS
    }
    Ok(out)
}

/// Deleted clips go from the folders too: a link left there would keep their space in use.
pub fn forget(root: &Path, deleted: &[String]) {
    let Ok(notes) = fs::read_dir(root.join(DIR)) else { return };
    let names: Vec<String> = deleted.iter().filter_map(|p| Path::new(p).file_name()).map(|f| f.to_string_lossy().to_lowercase()).collect();
    for note in notes.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
        let mut was = made(&note);
        let (dir, before) = (root.join(DIR).join(&was.folder), was.files.len());
        was.files.retain(|f, _| !names.contains(&f.to_lowercase()) || (fs::remove_file(dir.join(f)).is_err() && dir.join(f).exists()));
        if was.files.len() != before
            && let Ok(b) = serde_json::to_vec(&was)
        {
            let _ = fs::write(&note, b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collection_is_a_folder_of_links_and_only_ours_are_removed() {
        let root = std::env::temp_dir().join(format!("hindsight-coll-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (pc, nas) = (root.join("pc"), root.join("nas"));
        for d in [pc.join("CS2"), nas.join("Valorant")] {
            fs::create_dir_all(d).unwrap();
        }
        let clip = |p: PathBuf, text: &str| {
            fs::write(&p, text).unwrap();
            p.to_string_lossy().into_owned()
        };
        let a = clip(nas.join("Valorant").join("Ace.mkv"), "ace");
        let b = clip(nas.join("Valorant").join("Clutch.mp4"), "clutch");
        let c = clip(pc.join("CS2").join("New.mkv"), "new");
        let (pcs, nass) = (pc.to_string_lossy().into_owned(), nas.to_string_lossy().into_owned());
        let keep: Vec<String> = ["ace.mkv", "clutch.mp4", "new.mkv"].map(String::from).into();
        let all = [a.clone(), b.clone(), c.clone()];
        let run = |name: &str, keep: &[String], paths: &[String]| open(&pcs, &nass, "c1", name, keep, paths).unwrap();

        let dir = PathBuf::from(run("My: edit", &keep, &all).path);
        assert_eq!(dir, nas.join(DIR).join("My edit"), "on the NAS, where its clips are");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3, "its clips and nothing else, for Ctrl+A");
        // A link is the clip itself, not a copy.
        fs::write(&a, "ace!").unwrap();
        assert_eq!(fs::read_to_string(dir.join("Ace.mkv")).unwrap(), "ace!");
        // A clip replaced by its edit is a new file: linked again. Your own file stays.
        fs::remove_file(&b).unwrap();
        clip(PathBuf::from(&b), "trimmed");
        fs::write(dir.join("edit.aep"), "mine").unwrap();
        assert_eq!(run("My: edit", &keep, &all).failed, 0);
        assert_eq!(fs::read_to_string(dir.join("Clutch.mp4")).unwrap(), "trimmed");
        // One that can't be found right now keeps its link; one taken out loses it, not the clip.
        run("My: edit", &keep[..2], &all[..1]);
        assert!(dir.join("Clutch.mp4").exists() && !dir.join("New.mkv").exists() && Path::new(&c).exists());
        // Another collection with the same name has its own folder; a renamed one keeps its files.
        let two = open(&pcs, &nass, "c2", "My edit", &keep[..1], &all[..1]).unwrap().path;
        assert!(two.ends_with("My edit (2)"));
        let dir = PathBuf::from(run("Done", &keep[..2], &all[..2]).path);
        assert!(dir.ends_with("Done") && dir.join("edit.aep").exists() && !nas.join(DIR).join("My edit").exists());
        // A deleted clip's links go everywhere, then the collection's: never the clips or your file.
        forget(&nas, &[a.clone()]);
        assert!(!dir.join("Ace.mkv").exists() && !Path::new(&two).join("Ace.mkv").exists());
        run("", &[], &[]);
        assert_eq!(fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>(), ["edit.aep"]);
        assert!([&a, &b, &c].iter().all(|p| Path::new(p).exists()));
        // Nothing of it is listed as a clip.
        assert!(open(&pcs, &nass, "../x", "x", &keep, &all).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
