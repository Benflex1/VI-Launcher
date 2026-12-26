use super::*;
use serde_json::{Value, json};
use std::sync::Mutex;

const RAW: &str = "https://raw.githubusercontent.com";

fn wanted(id: &str, name: &str, author: &str, project: Option<&str>) -> Wanted {
    Wanted {
        id: id.into(),
        name: name.into(),
        author: author.into(),
        project: project.map(str::to_owned),
    }
}

fn listed(id: &str, name: &str, author: &str, homepage: &str, images: &[&str]) -> Listed {
    Listed {
        id: id.into(),
        name: name.into(),
        author: author.into(),
        homepage: homepage.into(),
        images: images.iter().map(|image| (*image).to_owned()).collect(),
    }
}

/// The community's list as it is stored, with these mods.
fn community(data: &Path, mods: &[(&str, &str, &str)]) {
    let mods: Vec<Value> = mods
        .iter()
        .map(|(id, author, upstream)| {
            json!({
                "id": id, "name": id, "version": "1", "author": author, "library": format!("{id}.so"),
                "path": id, "upstream": upstream,
            })
        })
        .collect();
    let folders: BTreeMap<&str, String> = mods
        .iter()
        .map(|entry| (entry["id"].as_str().unwrap(), "f".repeat(40)))
        .collect();
    let list = json!({
        "commit": "5".repeat(40), "time": "2026-12-25T15:03:03Z", "rust": "1.100.1",
        "folders": folders, "list": { "schema_version": 1, "mods": mods, "linked": [] },
    });
    let path = catalogue::List::Native.stored_at(data);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, list.to_string()).unwrap();
}

/// The pictures of each mod, as the page gets them.
fn pictures(data: &Path) -> BTreeMap<String, Vec<String>> {
    let list = catalogue::current(data, catalogue::List::Native).unwrap();
    let mods = list.entries.iter().filter(|mod_| !mod_.pictures.is_empty());
    mods.map(|mod_| (mod_.id.clone(), mod_.pictures.clone()))
        .collect()
}

#[test]
fn a_readme_shows_the_pictures_of_its_mod_in_their_order() {
    let readme = r#"
# Storms ![build](https://img.shields.io/badge/build-passing-green)
<!-- ![old](docs/old.png) -->
<p align="center"><IMG width="600" data-src="no.png" SRC="docs/banner.png" alt="a > b"></p>
[![Shot](<docs/a storm.png> "Title")](https://example.com)
![again](./docs/banner.png) ![root](/media/one.webp?raw=true)
![on the web page](https://github.com/Ana/Storms/blob/main/docs/two.jpg)
![attached](https://github.com/user-attachments/assets/3ae8351c-ce1f-4a3d-8c87-41cac9ef0346)
<img src='https://user-images.githubusercontent.com/1/2-3.gif'/>
![elsewhere](https://i.example.com/a.png) ![out](../../other/secret.png) ![vector](docs/logo.svg)
![give](docs/ko-fi.png) ![data](data:image/png;base64,AAAA) ![plain](http://github.com/a.png) ![cut](docs/
"#;
    assert_eq!(
        shown(readme, "ana/storms"),
        [
            format!("{RAW}/ana/storms/HEAD/docs/banner.png"),
            format!("{RAW}/ana/storms/HEAD/docs/a%20storm.png"),
            format!("{RAW}/ana/storms/HEAD/media/one.webp"),
            format!("{RAW}/Ana/Storms/main/docs/two.jpg"),
            "https://github.com/user-attachments/assets/3ae8351c-ce1f-4a3d-8c87-41cac9ef0346"
                .into(),
            "https://user-images.githubusercontent.com/1/2-3.gif".into(),
        ]
    );
    let many: String = (0..30).map(|at| format!("![]({at}.png)")).collect();
    assert_eq!(shown(&many, "a/b").len(), MAX_PICTURES);
    for broken in [
        "![",
        "![]",
        "![](",
        "<img",
        "<img src=",
        "<img src=>",
        "<!--",
        "é![é](é.png)<ïmg>",
    ] {
        assert!(shown(broken, "a/b").len() < 2, "{broken}");
    }
}

#[test]
fn a_mod_is_the_same_only_by_the_same_people() {
    let storm = wanted("storms", "Storm Season", "ana", Some("ana/storms"));
    let page = "https://github.com/Ana/Storms";
    let is = |mod_: &Wanted, id: &str, name: &str, author: &str, page: &str| {
        same(mod_, &listed(id, name, author, page, &[]))
    };
    assert!(is(&storm, "storm-season", "storm-season", "someone", page));
    assert!(!is(&storm, "rain", "Rain", "ana", page), "her other mod");
    let theirs = "https://github.com/bo/storms";
    assert!(!is(&storm, "storms", "Storm Season", "bo", theirs));

    // A port names whom it is from, and has a project of its own.
    let port = wanted(
        "storms",
        "Storms",
        "Ana B, PengVIn port by cy",
        Some("cy/port"),
    );
    assert!(is(&port, "storms", "Storms", "ana b", page));
    assert!(!is(&port, "storms", "Storms", "an", page));
    assert!(!is(&port, "storms", "Storms", "Banana", page));
    let without = wanted("storms", "Storms", "Dee", None);
    assert!(!is(
        &without,
        "storms",
        "Storms",
        "Bo",
        "https://example.com"
    ));
}

#[test]
fn pictures_come_from_the_other_list_and_then_from_the_readme() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path();
    let get = |_: &str, _: usize| -> Result<Vec<u8>, String> { panic!("nothing to read") };
    assert!(!update(data, &[], get).unwrap(), "no list yet");

    community(
        data,
        &[
            ("storms", "ana", "https://github.com/ana/storms"),
            ("cars", "bo", "https://github.com/bo/Cars"),
            ("one", "cy", "https://github.com/cy/both"),
            ("two", "cy", "https://github.com/cy/both"),
            ("gone", "dee", "https://github.com/dee/gone"),
            ("homeless", "eli", ""),
        ],
    );
    assert!(pictures(data).is_empty());
    let image = format!("{RAW}/ana/storms/main/a.png");
    let list = [listed(
        "storms",
        "Storms",
        "ana",
        "https://github.com/ana/storms",
        &[&image, "https://example.com/b.png"],
    )];
    let asked = Mutex::new(vec![]);
    let get = |address: &str, _: usize| {
        asked.lock().unwrap().push(address.to_owned());
        match address.contains("cars") {
            true => Ok(b"![](shot.png)".to_vec()),
            false => Err("404".to_owned()),
        }
    };
    assert!(update(data, &list, get).unwrap());
    let shot = format!("{RAW}/bo/cars/HEAD/shot.png");
    let both = BTreeMap::from([
        ("storms".to_owned(), vec![image.clone()]),
        ("cars".to_owned(), vec![shot.clone()]),
    ]);
    assert_eq!(pictures(data), both, "read again, because they changed");
    let mut first = std::mem::take(&mut *asked.lock().unwrap());
    first.sort();
    assert_eq!(
        first,
        [
            format!("{RAW}/bo/cars/HEAD/README.md"),
            format!("{RAW}/dee/gone/HEAD/README.md")
        ],
        "not the one two mods share"
    );

    // What is known is not read again, and stays without a connection.
    assert!(!update(data, &list, get).unwrap());
    assert_eq!(asked.lock().unwrap().len(), 1, "only the one that failed");
    assert!(!update(data, &[], |_, _| Err("no connection".into())).unwrap());
    assert_eq!(pictures(data), both);

    // An old README is read again, and what it showed before goes.
    let mut stored = load(data);
    stored.mods.insert("cars".into(), vec![shot]);
    stored.readmes.insert(
        "bo/cars".into(),
        Readme {
            read: 1,
            pictures: vec!["https://example.com/x.png".into()],
        },
    );
    fs::write(stored_at(data), serde_json::to_vec(&stored).unwrap()).unwrap();
    assert!(update(data, &list, |_, _| Ok(b"No pictures any more.".to_vec())).unwrap());
    assert_eq!(pictures(data).keys().collect::<Vec<_>>(), ["storms"]);
}

#[test]
fn a_changed_file_leads_to_no_other_server() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path();
    community(data, &[("storms", "ana", "")]);
    let good = format!("{RAW}/ana/storms/HEAD/a.png");
    let stored = json!({ "readmes": {}, "mods": { "storms": [
        "https://example.com/a.png", "file:///etc/passwd", "https://github.com/ana/storms/releases/download/1/a.png", good,
    ] } });
    fs::write(stored_at(data), stored.to_string()).unwrap();
    assert_eq!(pictures(data)["storms"], [good]);
    fs::write(stored_at(data), "{").unwrap();
    assert!(pictures(data).is_empty());
}
