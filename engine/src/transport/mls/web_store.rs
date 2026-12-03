// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Browser only: the phone database (already sealed with the passphrase key,
//! see mls/core store) kept as one value in IndexedDB, so it survives a
//! reload. Plain IndexedDB calls, no extra library.
use anyhow::{Result, anyhow};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{IdbDatabase, IdbOpenDbRequest, IdbRequest, IdbTransactionMode};

const DB: &str = "burumy-mls";
const STORE: &str = "db";

fn js(e: JsValue) -> anyhow::Error {
    anyhow!("browser storage: {e:?}")
}

/// Wait for an IndexedDB request.
async fn done(req: &IdbRequest) -> Result<JsValue> {
    let p = js_sys::Promise::new(&mut |ok, bad| {
        let r1 = req.clone();
        let on_ok = Closure::once_into_js(move |_: web_sys::Event| {
            let _ = ok.call1(&JsValue::NULL, &r1.result().unwrap_or(JsValue::UNDEFINED));
        });
        let on_bad = Closure::once_into_js(move |_: web_sys::Event| {
            let _ = bad.call1(&JsValue::NULL, &JsValue::from_str("request failed"));
        });
        req.set_onsuccess(Some(on_ok.unchecked_ref()));
        req.set_onerror(Some(on_bad.unchecked_ref()));
    });
    wasm_bindgen_futures::JsFuture::from(p).await.map_err(js)
}

async fn open() -> Result<IdbDatabase> {
    let f = web_sys::window().ok_or_else(|| anyhow!("no window"))?.indexed_db().map_err(js)?.ok_or_else(|| anyhow!("no IndexedDB"))?;
    let req: IdbOpenDbRequest = f.open_with_u32(DB, 1).map_err(js)?;
    let up = Closure::once_into_js(move |e: web_sys::Event| {
        if let Some(db) = e
            .target()
            .and_then(|t| t.dyn_into::<IdbOpenDbRequest>().ok())
            .and_then(|r| r.result().ok())
            .and_then(|v| v.dyn_into::<IdbDatabase>().ok())
            && !db.object_store_names().contains(STORE)
        {
            let _ = db.create_object_store(STORE);
        }
    });
    req.set_onupgradeneeded(Some(up.unchecked_ref()));
    done(&req).await?.dyn_into::<IdbDatabase>().map_err(js)
}

pub async fn load(key: &str) -> Result<Option<Vec<u8>>> {
    let db = open().await?;
    let tx = db.transaction_with_str(STORE).map_err(js)?;
    let v = done(&tx.object_store(STORE).map_err(js)?.get(&JsValue::from_str(key)).map_err(js)?).await?;
    db.close();
    if v.is_undefined() || v.is_null() {
        return Ok(None);
    }
    Ok(Some(js_sys::Uint8Array::new(&v).to_vec()))
}

pub async fn save(key: &str, bytes: &[u8]) -> Result<()> {
    let db = open().await?;
    let tx = db.transaction_with_str_and_mode(STORE, IdbTransactionMode::Readwrite).map_err(js)?;
    let v = js_sys::Uint8Array::from(bytes);
    done(&tx.object_store(STORE).map_err(js)?.put_with_key(&v, &JsValue::from_str(key)).map_err(js)?).await?;
    db.close();
    Ok(())
}

/// Log-out: this browser forgets the phone database.
pub async fn remove(key: &str) -> Result<()> {
    let db = open().await?;
    let tx = db.transaction_with_str_and_mode(STORE, IdbTransactionMode::Readwrite).map_err(js)?;
    done(&tx.object_store(STORE).map_err(js)?.delete(&JsValue::from_str(key)).map_err(js)?).await?;
    db.close();
    Ok(())
}
