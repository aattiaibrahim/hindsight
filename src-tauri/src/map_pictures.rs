//! Each map's picture, for the corner of the Discord card. Only addresses: Discord loads them.

/// Makes them small and square: some are 7 MB, for a spot 22 pixels wide.
const SMALL: &str = "https://wsrv.nl/?w=128&h=128&fit=cover&output=jpg&url=";
const VALORANT: &str = "media.valorant-api.com/maps/";
const SIEGE: &str = "staticctf.ubisoft.com/J3yJr34U2pZ2Ieem48Dwy9uqj5PNUQTn/";
/// Screenshots free to use in CS2 projects. Fixed to one version, and only Valve's maps are
/// listed: the collection also has community maps.
const CS2: &str = "cdn.jsdelivr.net/gh/ghostcap-gaming/cs2-map-images@2b24f0bef2977698a168a1b52c8e2f50fcbf32e3/cs2/";

/// The picture of `map` (as the match line names it) in `game`. None: not one of these.
pub fn of(game: &str, map: &str) -> Option<String> {
    let game = game.to_lowercase();
    if game.contains("valorant") {
        valorant(map).map(|id| format!("{SMALL}{VALORANT}{id}/splash.png"))
    } else if game.contains("rainbow six") {
        siege(map).map(|path| format!("{SMALL}{SIEGE}{path}"))
    } else if game.contains("counter-strike 2") || game == "cs2" {
        cs2(map).map(|file| format!("{SMALL}{CS2}{file}.png"))
    } else {
        None
    }
}

fn valorant(map: &str) -> Option<&'static str> {
    Some(match map {
        "Abyss" => "224b0a95-48b9-f703-1bd8-67aca101a61f",
        "Ascent" => "7eaecc1b-4337-bbf6-6ab9-04b8f06b3319",
        "Bind" => "2c9d57ec-4431-9c5e-2939-8f9ef6dd5cba",
        "Breeze" => "2fb9a4fd-47b8-4e7d-a969-74b4046ebd53",
        "Corrode" => "1c18ab1f-420d-0d8b-71d0-77ad3c439115",
        "Fracture" => "b529448b-4d60-346e-e89e-00a4c527a405",
        "Haven" => "2bee0dc9-4ffe-519b-1cbd-7fbe763a6047",
        "Icebox" => "e2ad5c54-4114-a870-9641-8ea21279579a",
        "Lotus" => "2fe4ed3a-450a-948b-6d6b-e89a78e680a9",
        "Pearl" => "fd267378-4d1d-484f-ff52-77821ed10dc2",
        "Split" => "d960549e-485c-e861-8d71-aa9d1aed12a2",
        "Summit" => "756da597-416b-c0f2-f47b-afbdf28670bc",
        "Sunset" => "92584fbe-486a-b1b2-9faa-39b0f486b498",
        _ => return None,
    })
}

fn siege(map: &str) -> Option<&'static str> {
    Some(match map {
        "Bank" => "6ilgtuzucX7hEu2MvjhRtp/c7c7e63cff53c8b2192fdec68a736619/R6S_Maps_Bank_EXT.jpg",
        "Border" => "4hqsrL3cokFqedkfjiEaGf/655acbe5ae4ffab54f742d17f929d2af/R6S_Maps_Border_EXT.jpg",
        "Calypso Casino" => "3Q3GWe0iPQ15DhqgukvMkR/6ab28980dfa75673087df15ad4568489/R6S_Maps_CalypsoCasino_Background.png",
        "Chalet" => "Km3ZJUM7ZMVbGsi6gad5Y/5656a6da468b39f5e8effe5307592f28/R6S_Maps_Chalet_EXT.jpg",
        "Clubhouse" => "1vCw5eD2XzxZlv6Au1gtui/06a84bacaacab62937dd6d4d8ae393c7/R6S_Maps_ClubHouse_EXT.jpg",
        "Coastline" => "5GfAQ3pXCJnDqiqaDH3Zic/a59f16615dbe5b65bd02669353067620/r6s-maps-coastline-thumb.jpg",
        "Consulate" => "fK2eXk5ne1HUzXkki76qb/54571ed70705051825a70beb2018c5e8/ModernizedMap_Consulate_keyart.jpg",
        "Emerald Plains" => "1IGW5GG24TGEv3q8bRc9aJ/a73e0dc1fd385b4afd32cd3a2592a294/r6s_maps_emeraldplains__1_.jpg",
        "Favela" => "5x991vPOlYbFlynxn9tmn8/96fac98b7b7f7ae54076e0bbcb4dcc42/r6-maps-favela__1_.jpg",
        "Fortress" => "1MrLwvq61aSSvvUj3dDiZg/58bd501d0064d7b453396bb5a2bd56be/fortress-reworked-thumbnail.jpg",
        "Hereford Base" => "1QHhMYSliWgWXFLxZj19hz/44197c1d98498d8a77618076a19ce538/r6-maps-hereford.jpg",
        "House" => "28OaEZAY3stNFr0wSvW9MB/bd20f04213f2ab707eac4320360ba1fb/R6S_House_thumbnail.jpg",
        "Kafe Dostoyevsky" => "2nIuPSHvbM57TK90VSwBEm/c9b6b012d961c03a930902fb14e36ea1/R6S_Maps_RussianCafe_EXT.jpg",
        "Kanal" => "4VHR8uZRGkHqvtZxtmibtc/da988c2cab37f1cb186535fc9ba40bea/r6-maps-kanal.jpg",
        "Lair" => "423IqxUqD6yfPEy6CissY0/8fadc01d9fe5ec8695b80be8be9850a7/ModernizedMap_Lair_keyart.jpg",
        "Nighthaven Labs" => "57i2PyuzpgVFzOvLUSAItO/97a571fdb6f568ae69951b75f572d361/ModernizedMap_Nighthaven_keyart.jpg",
        "Oregon" => "Z9a0gU7iR0vfcbXtoJUOW/98c0c194937998b8c1310788bd874d57/r6s_maps_oregon_thumbnail.jpg",
        "Outback" => "1vqGVW6pqBZlLKp4h86NnB/08a7e337c0cfa604cde79e755fedb397/r6-maps-outback.jpg",
        "Presidential Plane" => "3YSN2V0HWsddcQq82Iqihn/d3e03012e8909be26f8274b7f9b3bf19/r6-maps-plane.jpg",
        "Skyscraper" => "7vblsbhmSPLsI3pQJ5Dqx9/addc0558833504849fe5ebeafe5fbd5a/skycraper_modernized_keyart.jpg",
        "Stadium Bravo" => "4QoneYZ2YonTyI3EcHlEmf/c30b077938a9f2ce2b26a6d6bd0c7935/R6S_Stadium_Bravo_thumbnail.jpg",
        "Theme Park" => "2immPCOZj6tTHMM9zeBg5B/ba237774ba7d2b1e069b6b6065a60207/themepark_modernized_keyart.jpg",
        "Tower" => "6ZMBunxANmzTNr42wwzggb/3a19c506f9e3f910e34da21095686fa9/r6-maps-tower.jpg",
        "Villa" => "Io6dxNeHbCbJoF9WLJf9s/0b9ed52de358585c47c327c46907d1cd/r6s-maps-villa-thumb.jpg",
        "Yacht" => "smDP6lSSaB6Daa7bLZxHZ/d6cc60d76e553e91503a474ff0bc148b/r6-maps-yacht.jpg",
        _ => return None,
    })
}

fn cs2(map: &str) -> Option<&'static str> {
    Some(match map {
        "Ancient" => "de_ancient",
        "Anubis" => "de_anubis",
        "Baggage" => "ar_baggage",
        "Cache" => "de_cache",
        "Dust II" => "de_dust2",
        "Inferno" => "de_inferno",
        "Italy" => "cs_italy",
        "Mirage" => "de_mirage",
        "Nuke" => "de_nuke",
        "Office" => "cs_office",
        "Overpass" => "de_overpass",
        "Pool Day" => "ar_pool_day",
        "Shoots" => "ar_shoots",
        "Train" => "de_train",
        "Vertigo" => "de_vertigo",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::of;

    #[test]
    fn a_map_has_its_own_games_picture() {
        assert!(of("VALORANT", "Haven").unwrap().ends_with("&url=media.valorant-api.com/maps/2bee0dc9-4ffe-519b-1cbd-7fbe763a6047/splash.png"));
        assert!(of("Tom Clancy's Rainbow Six Siege", crate::siege_replay::map_name("407193663917")).unwrap().ends_with("/R6S_Maps_ClubHouse_EXT.jpg"));
        assert!(of("Counter-Strike 2", "Dust II").unwrap().ends_with("/cs2/de_dust2.png"));
        assert_eq!([of("VALORANT", "Mirage"), of("Counter-Strike 2", "Aim Botz"), of("Fortnite", "Haven"), of("VALORANT", "")], [None, None, None, None]);
        // Discord turns down longer addresses.
        assert!(of("Rainbow Six Siege", "Calypso Casino").unwrap().len() <= 256);
    }
}
