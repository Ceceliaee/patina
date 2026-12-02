use super::*;
use sqlx::Executor;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Default)]
struct MemoryStore {
    records: Mutex<BTreeMap<String, (String, Option<String>)>>,
    legacy: Mutex<Option<String>>,
    fail_cleanup: Mutex<bool>,
}

impl CredentialStore for MemoryStore {
    fn candidates(&self) -> Result<Vec<String>, String> {
        Ok(self.records.lock().unwrap().keys().cloned().collect())
    }
    fn prepare(&self, identity: &str) -> Result<String, String> {
        let id = uuid::Uuid::new_v4().to_string();
        self.records
            .lock()
            .unwrap()
            .insert(id.clone(), (identity.into(), None));
        Ok(id)
    }
    fn write(&self, id: &str, _: &str, secret: &str) -> Result<(), String> {
        self.records.lock().unwrap().get_mut(id).unwrap().1 = Some(secret.into());
        Ok(())
    }
    fn read(&self, id: &str, identity: &str) -> Result<Option<String>, String> {
        Ok(self
            .records
            .lock()
            .unwrap()
            .get(id)
            .filter(|(bound, _)| bound == identity)
            .and_then(|(_, secret)| secret.clone()))
    }
    fn remove(&self, id: &str) -> Result<(), String> {
        if *self.fail_cleanup.lock().unwrap() {
            return Err("cleanup denied".into());
        }
        self.records.lock().unwrap().remove(id);
        Ok(())
    }
    fn read_legacy(&self) -> Result<Option<String>, String> {
        Ok(self.legacy.lock().unwrap().clone())
    }
    fn retire_legacy(&self) -> Result<(), String> {
        *self.legacy.lock().unwrap() = None;
        Ok(())
    }
}

async fn database() -> SqlitePool {
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    pool.execute(crate::data::schema::CURRENT_BASELINE_SCHEMA_SQL)
        .await
        .unwrap();
    pool
}

fn input(secret: Option<&str>) -> SaveConfigInput {
    SaveConfigInput {
        url: "https://example.invalid/dav".into(),
        username: "alice".into(),
        remote_dir: Some("/Patina".into()),
        password_update: secret.map_or(PasswordUpdate::Keep, |s| PasswordUpdate::Replace {
            password: s.into(),
        }),
        operation_id: uuid::Uuid::new_v4().to_string(),
    }
}

async fn assert_pair(pool: &SqlitePool, store: &MemoryStore, secret: &str, username: &str) {
    let state = repository::load_state(pool).await.unwrap();
    assert_eq!(state.config.as_ref().unwrap().username, username);
    assert_eq!(password(store, &state).unwrap().as_deref(), Some(secret));
    let rows = crate::data::repositories::settings::load_rows(pool, None, None)
        .await
        .unwrap();
    assert!(
        rows.iter().all(|row| !row.value.contains(secret)),
        "secret was persisted in SQLite"
    );
}

#[tokio::test]
async fn sqlite_failure_and_cleanup_failure_have_distinct_commit_outcomes() {
    let pool = database().await;
    let store = MemoryStore::default();
    save_in_pool(&pool, &store, input(Some("old-secret")))
        .await
        .unwrap();
    pool.execute("CREATE TRIGGER reject_config BEFORE UPDATE ON settings WHEN NEW.key='webdav_backup_url' BEGIN SELECT RAISE(ABORT, 'injected transaction failure'); END").await.unwrap();
    *store.fail_cleanup.lock().unwrap() = true;
    assert!(save_in_pool(&pool, &store, input(Some("new-secret")))
        .await
        .is_err());
    assert_pair(&pool, &store, "old-secret", "alice").await;
    assert!(
        snapshot_in_pool(&pool, &store)
            .await
            .unwrap()
            .cleanup_pending
    );
    pool.execute("DROP TRIGGER reject_config").await.unwrap();
    let mut request = input(Some("committed-secret"));
    request.username = "bob".into();
    let saved = save_in_pool(&pool, &store, request).await.unwrap();
    assert!(saved.cleanup_pending);
    assert_pair(&pool, &store, "committed-secret", "bob").await;
    *store.fail_cleanup.lock().unwrap() = false;
    assert!(
        !snapshot_in_pool(&pool, &store)
            .await
            .unwrap()
            .cleanup_pending
    );
    assert_eq!(store.candidates().unwrap().len(), 1);
}

#[tokio::test]
async fn recovery_at_each_commit_boundary_and_lost_reply_are_idempotent() {
    let pool = database().await;
    let store = MemoryStore::default();
    save_in_pool(&pool, &store, input(Some("old-secret")))
        .await
        .unwrap();
    let old = repository::load_state(&pool).await.unwrap();
    let config = old.config.as_ref().unwrap();
    let identity = repository::target_identity(config);
    // Restart with a durable candidate record but no credential / no DB commit.
    for write_secret in [false, true] {
        let candidate = store.prepare(&identity).unwrap();
        if write_secret {
            store.write(&candidate, "alice", "orphan-secret").unwrap();
        }
        snapshot_in_pool(&pool, &store).await.unwrap();
        assert_pair(&pool, &store, "old-secret", "alice").await;
        assert_eq!(store.candidates().unwrap().len(), 1);
    }
    // Restart after commit but before cleanup. Readers must choose the new generation.
    let candidate = store.prepare(&identity).unwrap();
    store.write(&candidate, "alice", "new-secret").unwrap();
    let request = input(Some("new-secret"));
    repository::commit_config(&pool, Some(config), &candidate, &request.operation_id, None)
        .await
        .unwrap();
    let recovered = snapshot_in_pool(&pool, &store).await.unwrap();
    assert!(recovered.has_secret);
    assert_pair(&pool, &store, "new-secret", "alice").await;
    assert_eq!(store.candidates().unwrap(), vec![candidate.clone()]);
    // Retrying the original operation after its response was lost creates no generation.
    save_in_pool(&pool, &store, request).await.unwrap();
    assert_eq!(store.candidates().unwrap(), vec![candidate]);
}

#[tokio::test]
async fn keep_migrates_legacy_once_and_foreign_or_restored_references_cannot_resolve() {
    let pool = database().await;
    let store = MemoryStore::default();
    *store.legacy.lock().unwrap() = Some("legacy-secret".into());
    pool.execute("INSERT INTO settings(key,value) VALUES('webdav_backup_url','https://example.invalid/dav'),('webdav_backup_username','alice')").await.unwrap();
    assert!(snapshot_in_pool(&pool, &store).await.unwrap().has_secret);
    save_in_pool(&pool, &store, input(None)).await.unwrap();
    assert!(store.read_legacy().unwrap().is_none());
    assert_pair(&pool, &store, "legacy-secret", "alice").await;
    let ids = store.candidates().unwrap();
    save_in_pool(&pool, &store, input(None)).await.unwrap();
    assert_eq!(store.candidates().unwrap(), ids);
    let mut changed = input(None);
    changed.username = "bob".into();
    save_in_pool(&pool, &store, changed).await.unwrap();
    assert_pair(&pool, &store, "legacy-secret", "bob").await;
    let foreign = MemoryStore::default();
    assert!(!snapshot_in_pool(&pool, &foreign).await.unwrap().has_secret);
    let mut tx = pool.begin().await.unwrap();
    repository::detach_for_restore(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    assert!(!snapshot_in_pool(&pool, &store).await.unwrap().has_secret);
    assert!(store.candidates().unwrap().is_empty());
    assert!(save_in_pool(&pool, &store, input(None)).await.is_err());
}
