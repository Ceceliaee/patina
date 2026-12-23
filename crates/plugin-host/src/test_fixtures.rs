//! Real guests compiled from the plugin workspace, signed only in test memory.
use crate::{Host, Package};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::LazyLock,
};

// The same publisher must survive closing and reopening temporary profiles.
static KEY: LazyLock<Ed25519KeyPair> = LazyLock::new(|| {
    let bytes = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(bytes.as_ref()).unwrap()
});

pub fn publisher() -> &'static str {
    static ID: LazyLock<String> = LazyLock::new(|| STANDARD.encode(KEY.public_key()));
    &ID
}

/// Only this explicit constructor uses the test identity. Host::open always pins the real key.
pub fn open(root: PathBuf) -> Result<Host, String> {
    Host::open_with_publisher(root, publisher())
}

/// Drive a panel action with the same clock in the guest and its host bindings.
pub fn action_at(
    host: &mut Host,
    id: &str,
    generation: &str,
    action: String,
    now: i64,
) -> Result<Vec<crate::Control>, String> {
    host.dispatch(id, generation, crate::Event::Action(action), "en-US", now)
}

pub fn package(slug: &str) -> io::Result<Package> {
    package_in(
        slug,
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/plugin-fixtures/wasm32-unknown-unknown/release"),
    )
}

pub(super) fn package_in(slug: &str, guests: &Path) -> io::Result<Package> {
    if !matches!(slug, "focus" | "reminders") {
        return Err(io::Error::other("Unknown plugin fixture"));
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = root.join("plugins/official").join(slug);
    let module = guests.join(format!("patina_{slug}.wasm"));
    let wasm = fs::read(&module).map_err(|error| {
        io::Error::new(error.kind(), format!("Read {}: {error}", module.display()))
    })?;
    let mut package = Package::from_files(
        &fs::read(source.join("manifest.json"))?,
        wasm,
        None,
        Package::read_locales(&source)?,
    )?;
    if package.manifest.id != format!("patina.{slug}") {
        return Err(io::Error::other("Unexpected plugin fixture ID"));
    }
    package.validated_wasm().map_err(io::Error::other)?;
    package.sign(&KEY).map_err(io::Error::other)?;
    Ok(package)
}
