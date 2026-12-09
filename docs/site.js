// Real numbers next to the Download button, straight from GitHub. If GitHub
// can't be reached, the numbers written into the page stay.
(function () {
  var repo = "aattiaibrahim/hindsight";
  var mb = function (b) { return Math.round(b / 1048576) + " MB"; };
  var day = function (iso) { return new Date(iso).toLocaleDateString(undefined, { year: "numeric", month: "long", day: "numeric" }); };
  var set = function (id, text) { var el = document.getElementById(id); if (el && text) el.textContent = text; };
  var installer = function (r) { return (r.assets || []).find(function (a) { return /x64-setup\.exe$/i.test(a.name); }); };

  fetch("https://api.github.com/repos/" + repo + "/releases?per_page=100")
    .then(function (r) { if (!r.ok) throw new Error(r.status); return r.json(); })
    .then(function (list) {
      var apps = list.filter(function (r) { return /^v\d/.test(r.tag_name) && !r.prerelease && !r.draft; });
      if (!apps.length) return;
      var latest = apps[0];
      var exe = installer(latest);
      var total = apps.reduce(function (n, r) { var a = installer(r); return n + (a ? a.download_count : 0); }, 0);
      set("fact-version", "Version " + latest.tag_name.replace(/^v/, ""));
      if (exe) set("fact-size", mb(exe.size));
      // Download buttons fetch the installer itself (home.js then shows how to install it).
      if (exe) {
        document.querySelectorAll("[data-download]").forEach(function (a) { a.href = exe.browser_download_url; a.dataset.file = exe.name; });
        var again = document.getElementById("dl-again");
        if (again) again.href = exe.browser_download_url;
      }
      set("fact-releases", apps.length + " releases");
      var ago = function (iso) {
        var days = Math.floor((Date.now() - new Date(iso).getTime()) / 86400000);
        return days <= 0 ? "today" : days === 1 ? "yesterday" : days < 30 ? days + " days ago" : day(iso);
      };
      set("fact-updated", "Updated " + ago(latest.published_at));
      set("fact-date", "Released " + day(latest.published_at));
      if (total) set("fact-downloads", total.toLocaleString() + " downloads");
      document.querySelectorAll("[data-download-label]").forEach(function (a) { a.textContent = "Download " + latest.tag_name.replace(/^v/, ""); });
      set("nav-version", latest.tag_name);

      // The home page's latest versions: the first sentence of each one's notes.
      var latestList = document.getElementById("latest");
      if (latestList) {
        latestList.innerHTML = "";
        apps.slice(0, 4).forEach(function (r) {
          var a = document.createElement("a");
          a.href = "changelog.html";
          var v = document.createElement("span");
          v.className = "mono";
          v.textContent = r.tag_name.replace(/^v/, "");
          var d = document.createElement("span");
          d.className = "d mono";
          d.textContent = new Date(r.published_at).toLocaleDateString(undefined, { month: "short", day: "numeric" });
          var t = document.createElement("span");
          t.className = "t";
          var notes = (r.body || "").split(/\n#+\s*Install/i)[0].replace(/\*\*|__|`/g, "").trim();
          t.textContent = notes.split(/(?<=[.!?])\s/)[0] || "Bug fixes and improvements.";
          a.append(v, d, t);
          latestList.append(a);
        });
      }

      var log = document.getElementById("changelog");
      if (log) {
        log.innerHTML = "";
        apps.forEach(function (r) {
          var el = document.createElement("article");
          el.className = "release";
          var h = document.createElement("h3");
          var a = document.createElement("a");
          a.href = r.html_url;
          a.textContent = r.tag_name.replace(/^v/, "");
          var t = document.createElement("time");
          t.dateTime = r.published_at;
          t.textContent = day(r.published_at);
          h.append(a, t);
          // Release notes end with install instructions; only the changes are shown here, a line per sentence.
          var text = (r.body || "").split(/\n#+\s*Install/i)[0].replace(/\*\*|__|`/g, "").trim() || "Bug fixes and improvements.";
          var p = document.createElement("ul");
          p.className = "notes";
          // Some older notes lost their arrows on GitHub ("Settings ? Look"): put them back.
          text.replace(/ \? /g, " → ").split(/(?<=[.!])\s+(?=[A-Z"“])|\r?\n+/).forEach(function (s) {
            s = s.trim();
            if (!s) return;
            var li = document.createElement("li");
            var m = s.match(/^([A-Z][\w ,&'/+-]{1,40}):\s+(.*)$/);
            if (m) {
              var b = document.createElement("b");
              b.textContent = m[1] + ":";
              li.append(b, " " + m[2]);
            } else li.textContent = s;
            p.append(li);
          });
          el.append(h, p);
          log.append(el);
        });
      }
    })
    .catch(function () {
      var log = document.getElementById("changelog");
      if (log) log.innerHTML = '<p>Couldn\'t load the releases just now. <a href="https://github.com/' + repo + '/releases">See them on GitHub</a>.</p>';
    });
})();
