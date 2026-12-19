use base64::{Engine, engine::general_purpose::STANDARD};
use patina_plugin_host::{OFFICIAL_PUBLISHER, Package, official_slug};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

fn signing_key(path: &Path) -> io::Result<Ed25519KeyPair> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .map_err(|_| io::Error::other("generate publisher key"))?;
            let dir = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
            tmp.write_all(doc.as_ref())?;
            tmp.as_file().sync_all()?;
            match tmp.persist_noclobber(path) {
                Ok(_) => (),
                Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.error),
            }
            fs::read(path)?
        }
        Err(e) => return Err(e),
    };
    Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| io::Error::other("invalid publisher key"))
}

fn source_package(manifest: &Path, wasm: &Path) -> io::Result<Package> {
    let package = Package::from_files(
        &fs::read(manifest)?,
        fs::read(wasm)?,
        None,
        Package::read_locales(manifest.parent().unwrap_or_else(|| Path::new(".")))?,
    )?;
    package.validated_wasm().map_err(io::Error::other)?;
    Ok(package)
}

// The release key must already belong to the publisher trusted by installed clients.
fn release_key(encoded: Option<&str>, publisher: &str) -> io::Result<Ed25519KeyPair> {
    let encoded = encoded
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other("Missing PATINA_PLUGIN_SIGNING_KEY"))?;
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| io::Error::other("Expected a Base64 plugin signing key"))?;
    let key = Ed25519KeyPair::from_pkcs8(&bytes)
        .map_err(|_| io::Error::other("Expected an Ed25519 PKCS#8 plugin signing key"))?;
    if STANDARD.encode(key.public_key()) != publisher {
        return Err(io::Error::other(
            "Plugin signing key has the wrong publisher",
        ));
    }
    Ok(key)
}

fn official_package(
    manifest: &Path,
    wasm: &Path,
    encoded: Option<&str>,
    publisher: &str,
) -> io::Result<Package> {
    for file in [manifest, wasm] {
        if !file.symlink_metadata()?.is_file() {
            return Err(io::Error::other("Expected a regular plugin file"));
        }
    }
    let mut package = source_package(manifest, wasm)?;
    if official_slug(&package.manifest.id).is_none()
        || !semver::Version::parse(&package.manifest.version)
            .is_ok_and(|v| v.pre.is_empty() && v.build.is_empty())
    {
        return Err(io::Error::other("Expected a stable official plugin"));
    }
    package
        .sign(&release_key(encoded, publisher)?)
        .map_err(io::Error::other)?;
    Ok(package)
}

fn write_verified(package: &Package, output: &Path) -> io::Result<()> {
    let dir = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    package.write_zip(file.as_file_mut())?;
    let (verified, _) = Package::read_verified(file.path()).map_err(io::Error::other)?;
    if verified.publisher != package.publisher
        || verified.signature != package.signature
        || verified.manifest != package.manifest
        || verified.locales != package.locales
        || verified.wasm != package.wasm
    {
        return Err(io::Error::other(
            "Plugin ZIP differs from its signed inputs",
        ));
    }
    file.persist(output)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    let (package, output) = match args.as_slice() {
        [mode, rest @ ..] if mode == Path::new("--official") => {
            let [manifest, wasm, output] = rest else {
                return Err("Usage: pack-tool --official MANIFEST WASM OUTPUT.zip".into());
            };
            let key = env::var("PATINA_PLUGIN_SIGNING_KEY").ok();
            (
                official_package(manifest, wasm, key.as_deref(), OFFICIAL_PUBLISHER)?,
                output,
            )
        }
        [directory, output] => (Package::read_directory(directory)?, output),
        [directory, output, key] if directory.is_dir() => (
            Package::sign_directory(directory, &signing_key(key)?)?,
            output,
        ),
        [manifest, wasm, output, key] => {
            let mut package = source_package(manifest, wasm)?;
            package.sign(&signing_key(key)?)?;
            (package, output)
        }
        _ => {
            return Err(concat!(
                "Usage: pack-tool PLUGIN_FOLDER OUTPUT.zip [PUBLISHER_KEY]",
                " (or MANIFEST WASM OUTPUT.zip PUBLISHER_KEY",
                " or --official MANIFEST WASM OUTPUT.zip)"
            )
            .into());
        }
    };
    write_verified(&package, output)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_key_rejects_missing_invalid_and_unrelated_keys_without_echoing_them() {
        let other = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let encoded = STANDARD.encode(other.as_ref());
        for value in [
            None,
            Some(""),
            Some("bad!"),
            Some("AQID"),
            Some(encoded.as_str()),
        ] {
            let Err(error) = release_key(value, OFFICIAL_PUBLISHER) else {
                panic!("accepted invalid signing credentials");
            };
            if let Some(secret) = value.filter(|v| !v.is_empty()) {
                assert!(!error.to_string().contains(secret));
            }
        }
    }

    #[test]
    fn release_zip_round_trips_without_writing_proofs_or_keys_to_source() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let manifest = dir.join("manifest.json");
        let wasm = dir.join("compiled.wasm");
        let output = dir.join("release.zip");
        fs::create_dir(dir.join("locales"))?;
        fs::write(
            dir.join("locales/en-US.json"),
            r#"{"plugin.name":"Example"}"#,
        )?;
        fs::write(&wasm, b"\0asm\x01\0\0\0")?;
        let inputs = |id: &str, version: &str| {
            serde_json::json!({
                "id": id, "version": version, "name": "Example", "api": 8,
                "entry": "panel", "capabilities": ["panel"], "requires_service": true
            })
            .to_string()
        };
        let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
        let publisher = STANDARD.encode(key.public_key());
        let encoded = STANDARD.encode(doc.as_ref());
        let pack = || official_package(&manifest, &wasm, Some(&encoded), &publisher);
        for (id, version) in [("example.note", "1.0.0"), ("patina.note", "1.0.0-beta")] {
            fs::write(&manifest, inputs(id, version))?;
            assert!(pack().is_err());
        }
        fs::write(&manifest, inputs("patina.note", "1.0.0"))?;
        write_verified(&pack()?, &output)?;
        let (verified, _) = Package::read_verified(&output).map_err(io::Error::other)?;
        assert_eq!(verified.publisher, publisher);
        assert!(verified.manifest.requires_service);
        assert_eq!(verified.locales["en-US"]["plugin.name"], "Example");
        assert_eq!(verified.wasm, fs::read(&wasm)?);
        assert_eq!(fs::read_dir(dir)?.count(), 4);
        Ok(())
    }
}
