use std::path::PathBuf;

use super::reels;
use super::runtimes;
use crate::domain::project::Manifest;

fn manifest() -> Manifest {
    Manifest {
        kind: "reels".into(),
        main: "reel.json".into(),
        name: "R".into(),
        ..Default::default()
    }
}

fn setup() {
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    runtimes::init(home.join("Library/Application Support/app.officellm.desktop.dev/runtimes"));
    reels::init_assets(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../resources/reels"));
}

#[test]
#[ignore]
fn bundle_reel_dir() {
    setup();
    let dir = PathBuf::from(std::env::var("REEL_DIR").unwrap());
    let (html, _r, errs) = reels::bundle(&dir, &manifest()).unwrap();
    println!("ERRS {:?}", errs);
    std::fs::write(std::env::var("OUT_HTML").unwrap(), html).unwrap();
}

#[test]
#[ignore]
fn render_reel_dir() {
    setup();
    let dir = PathBuf::from(std::env::var("REEL_DIR").unwrap());
    let out = reels::remix(&dir, &manifest(), &|_| {}).unwrap();
    println!("OUT {}", out.display());
}
