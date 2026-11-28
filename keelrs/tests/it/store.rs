//! The SQLite store: the store contract, events kept across stores on one
//! file, and the lease shared between two stores on one file.

use keelrs::store::testing::contract;
use keelrs::store::{Store, StoreError};
use keelrs::testing::ScriptedModel;
use keelrs::{Error, InstanceId};

use crate::support::{agent, ask, once_free, runtime_on, temp_dir};

#[tokio::test]
async fn the_sqlite_store_keeps_the_contract() {
    let dir = temp_dir();
    let store = Store::sqlite(dir.path().join("keel.db")).await.unwrap();
    contract(&store).await;
}

#[tokio::test]
async fn events_survive_the_store() {
    let dir = temp_dir();
    let path = dir.path().join("keel.db");
    let agent = agent(|_| {}).await;
    let id = InstanceId::new("kept");

    let store = Store::sqlite(&path).await.unwrap();
    let model = ScriptedModel::new().reply("First.");
    let runtime = runtime_on(&store, &agent, &model);
    let instance = runtime.instance(&agent, id.clone()).unwrap();
    let first = instance.dispatch("One").await.unwrap();
    assert_eq!(instance.read(&first).await.unwrap().text(), "First.");
    drop((instance, runtime, store));

    // A second open of the same file: its migrations are already applied.
    let store = Store::sqlite(&path).await.unwrap();
    let model = ScriptedModel::new().reply("Second.");
    let runtime = runtime_on(&store, &agent, &model);
    let instance = runtime.instance(&agent, id).unwrap();
    let read = once_free(|| instance.read(&first)).await.unwrap();
    assert_eq!(read.text(), "First.");
    ask(&instance, "Two").await.unwrap();
    assert_eq!(model.requests()[0].messages, ["One", "First.", "Two"]);
}

#[tokio::test]
async fn two_stores_on_one_file_share_the_lease() {
    let dir = temp_dir();
    let path = dir.path().join("keel.db");
    let agent = agent(|_| {}).await;
    let id = InstanceId::new("shared");

    let first_model = ScriptedModel::new().reply("First.");
    let first = runtime_on(&Store::sqlite(&path).await.unwrap(), &agent, &first_model);
    let holder = first.instance(&agent, id.clone()).unwrap();
    ask(&holder, "One").await.unwrap();

    let second_model = ScriptedModel::new().reply("Second.");
    let second = runtime_on(&Store::sqlite(&path).await.unwrap(), &agent, &second_model);
    let other = second.instance(&agent, id).unwrap();
    let held = other.dispatch("Two").await;
    assert!(
        matches!(held, Err(Error::Store(StoreError::Held { .. }))),
        "got {held:?}"
    );

    drop((holder, first));
    let reply = once_free(|| other.ask("Two")).await.unwrap();
    assert_eq!(reply.text(), "Second.");
    assert_eq!(
        second_model.requests()[0].messages,
        ["One", "First.", "Two"]
    );
}
