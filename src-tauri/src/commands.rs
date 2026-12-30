//! Answers what the window asks for.

use crate::{
    platform, player,
    updates::{self, After},
    App,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use downdraft_engine::*;
use downdraft_ui::protocol::{Ask, Loaded, Tool};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;

const EXTENSION: &str = "https://github.com/StrongeGurke/downdraft/releases/latest/download/downdraft-firefox.xpi";
const EXTENSION_HELP: &str = "https://github.com/StrongeGurke/downdraft/blob/main/docs/EXTENSION.md";

pub async fn answer(app: &AppHandle, ask: Ask) -> std::result::Result<Value, Failure> {
    run(app, ask).await.map_err(|e| Failure { code: e.code().into(), message: e.to_string() })
}

fn json(v: impl Serialize) -> Result<Value> {
    serde_json::to_value(v).map_err(|e| Error::Io(e.into()))
}

// Most answers only say that it is done.
#[allow(clippy::unit_arg)]
async fn run(app: &AppHandle, ask: Ask) -> Result<Value> {
    let state = app.state::<App>();
    let e = &state.engine;
    match ask {
        Ask::Load => json(load(app)),
        // Handled where the window is.
        Ask::Ready | Ask::Focus { .. } | Ask::Closing { .. } => json(()),
        Ask::SetFocus { on } => json(e.set_focus(on)),
        Ask::SetTags { ids, tags } => json(e.set_tags(&ids, &tags)),
        Ask::SetPriority { ids, priority } => json(e.set_priority(&ids, priority)),
        Ask::FinishRecording { ids } => json(e.finish_recording(&ids)),
        Ask::Unpack { ids } => json(e.unpack(&ids)?),
        Ask::History => json(e.history()),
        Ask::Summary { since } => json(e.summary(since)),
        Ask::ExportHistory { csv } => json(e.export_history(csv)),
        Ask::ForgetHistory { numbers } => json(e.forget_history(&numbers)),
        Ask::ClearHistory => json(e.clear_history()),
        Ask::HostProfiles => json(e.host_profiles()),
        Ask::ClearHosts => json(e.clear_host_profiles()),
        Ask::Availability { url, source } => json(e.availability(&url, source.as_deref()).await?),
        Ask::Diagnose { route } => json(e.diagnose(route).await),
        Ask::ExportBackup { password } => json(e.export_backup(&password)?),
        Ask::UpdateVideoTool => json(e.update_video_tool().await?),
        Ask::Boost { minutes } => json(e.boost(minutes)),
        Ask::DiskSpace => json(e.disk_space()),
        Ask::PreviewBackup { text } => json(e.preview_backup(&text)?),
        Ask::ImportBackup { text, password } => {
            e.import_backup(&text, &password)?;
            // Autostart and the like follow the restored settings.
            json(set_settings(app, e.settings())?)
        }
        Ask::Probe { download } => json(e.probe(&download).await?),
        Ask::Expand { text } => json(extract_urls(&text).iter().flat_map(|u| expand(u)).take(5000).collect::<Vec<_>>()),
        Ask::Add { downloads, start } => json(e.add(downloads, start)?),
        Ask::Pause { ids } => json(e.pause(&ids)),
        Ask::Resume { ids } => json(e.resume(&ids)),
        Ask::Restart { ids } => json(e.restart(&ids).await),
        Ask::Remove { ids, files } => json(e.remove(&ids, files).await?),
        Ask::SetUrl { id, url } => json(e.set_url(id, &url)?),
        Ask::SetLogin { id, username, password } => json(e.set_login(id, &username, &password)?),
        Ask::Configure { id, limit, connections } => json(e.configure(id, limit, connections)?),
        Ask::MoveToQueue { ids, queue } => json(e.move_to_queue(&ids, &queue)?),
        Ask::Prioritize { ids } => json(e.prioritize(&ids)),
        Ask::SendTo { ids, destination } => json(e.send_to(&ids, &destination)?),
        Ask::SetSeeding { ids, on } => json(e.set_seeding(&ids, on).await?),
        Ask::SaveQueue { queue } => json(e.save_queue(queue)),
        Ask::RemoveQueue { id } => json(e.remove_queue(&id)?),
        Ask::SetQueueRunning { id, running } => json(e.set_queue_running(&id, running)),
        Ask::SetSettings { settings } => json(set_settings(app, *settings)?),
        Ask::SetSecret { key, value } => {
            e.set_secret(&key, &value)?;
            json(e.secrets())
        }
        Ask::AcceptTerms => json(e.accept_terms()),
        Ask::Interfaces => json(e.interfaces()),
        Ask::CheckRoute { route } => json(e.check_route(route).await?),
        Ask::CheckNews { server } => json(e.check_news(&server, None).await?),
        Ask::InstallComponent { id } => {
            e.install_component(&id).await?;
            json(tools(e))
        }
        Ask::RemoveComponent { id } => {
            e.remove_component(&id).await?;
            json(tools(e))
        }
        Ask::AccountInfo { account } => json(e.account_info(&account).await?),
        Ask::Library { account } => json(e.library(&account).await?),
        Ask::RemoteFiles { account, id } => json(e.remote_files(&account, &id).await?),
        Ask::FetchFromLibrary { account, id, files } => {
            json(e.fetch_from_library(&account, &id, files, NewDownload::default()).await?)
        }
        Ask::DeleteFromLibrary { account, id } => json(e.delete_from_library(&account, &id).await?),
        Ask::EditLibrary { account, id, name, tags, airlocked } => {
            json(e.edit_library(&account, &id, name.as_deref(), tags.as_deref(), airlocked).await?)
        }
        Ask::ControlLibrary { account, id, operation } => json(e.control_library(&account, &id, &operation).await?),
        Ask::RemoteMagnet { account, id } => json(e.remote_magnet(&account, &id).await?),
        Ask::RemoteLink { account, reference } => json(e.remote_link(&account, &reference).await?),
        Ask::IsCached { account, url, source } => json(e.is_cached(&account, &url, source.as_deref()).await?),
        Ask::Feeds { account } => json(e.feeds(&account).await?),
        Ask::AddFeed { account, feed } => json(e.add_feed(&account, &feed).await?),
        Ask::ControlFeed { account, id, operation } => json(e.control_feed(&account, &id, &operation).await?),
        Ask::StartSignIn { provider } => json(e.start_sign_in(&provider).await?),
        Ask::FinishSignIn { provider, account, code } => json(e.finish_sign_in(&provider, &account, &code).await?),
        Ask::SignInStorage { destination } => json(e.sign_in_storage(&destination).await?),
        Ask::CheckStorage { destination } => json(e.check_storage(&destination).await?),
        Ask::ForgetStorage { destination } => json(e.forget_storage(&destination).await?),
        Ask::CheckReputationKey => json(e.check_reputation_key().await?),
        Ask::Trackers { id: Some(id) } => json(e.trackers_of(id)?),
        Ask::Trackers { id: None } => json(e.trackers()),
        Ask::SetTrackers { id, list } => json(e.set_trackers(id, &list)?),
        Ask::Detail { id } => json(e.detail(id)?),
        Ask::Logo { id } => json(e.logo(id).await?.map(|png| STANDARD.encode(png))),
        Ask::ClearLogos => json(e.clear_logos()),
        Ask::Search { indexer, query, topic } => json(e.search(&indexer, &query, topic).await?),
        Ask::TestIndexer { indexer } => json(e.test_indexer(&indexer).await?),
        Ask::Grab { indexer, release } => json(e.grab(&indexer, &release).await?),
        Ask::Play { id, file } => json(player::download(app, id, file).await?),
        Ask::PlayCloud { account, reference, name } => {
            // Windows cannot be created while an event is being handled.
            tokio::task::yield_now().await;
            json(player::cloud(app, account, reference, name)?)
        }
        Ask::OpenFile { id, confirmed } => json(open_file(app, id, confirmed)?),
        Ask::RevealFile { id } => json(reveal_file(app, id)?),
        Ask::OpenUrl { url } => {
            if !url.starts_with("https://") {
                return Err(Error::InvalidUrl);
            }
            json(app.opener().open_url(url, None::<&str>).map_err(|_| Error::InvalidUrl)?)
        }
        Ask::ChooseDefaults => {
            // Windows lets only the user decide which program opens torrents.
            platform::register_types()?;
            let page = "ms-settings:defaultapps?registeredAppUser=Downdraft";
            json(app.opener().open_url(page, None::<&str>).map_err(|_| Error::NotFound)?)
        }
        Ask::InstallExtension { browser } => {
            crate::restart_bridge(app);
            // Firefox asks whether to install the add-on.
            if browser == "firefox" && e.exists(EXTENSION).await && platform::open_in_firefox(EXTENSION) {
                return json(());
            }
            json(app.opener().open_url(EXTENSION_HELP, None::<&str>).map_err(|_| Error::NotFound)?)
        }
        Ask::FinishAction { action } => json(platform::finish(app, action)),
        Ask::CheckUpdate => json(updates::check(app).await?),
        Ask::InstallUpdate => json(crate::quit_with(app, After::Restart)),
    }
}

fn load(app: &AppHandle) -> Loaded {
    let e = &app.state::<App>().engine;
    Loaded {
        items: e.items(),
        queues: e.queues(),
        settings: e.settings(),
        secrets: e.secrets(),
        version: env!("CARGO_PKG_VERSION").into(),
        has_scanner: e.has_scanner(),
        tools: tools(e),
        focused: e.focused(),
        boost: e.boost_left(),
        update: updates::state(app),
    }
}

fn tools(e: &Engine) -> Vec<Tool> {
    let one = |c: ComponentState| Tool {
        id: c.component.id.into(),
        name: c.component.name.into(),
        version: c.component.version.into(),
        publisher: c.component.publisher.into(),
        license: c.component.license.into(),
        size: c.component.size,
        installed: c.installed,
        external: c.external,
    };
    e.components().into_iter().map(one).collect()
}

fn set_settings(app: &AppHandle, settings: Settings) -> Result<()> {
    let e = &app.state::<App>().engine;
    let old = e.settings();
    e.set_settings(settings.clone())?;
    if old.autostart != settings.autostart {
        let auto = app.autolaunch();
        let _ = if settings.autostart { auto.enable() } else { auto.disable() };
    }
    if old.browser_integration != settings.browser_integration {
        crate::restart_bridge(app);
    }
    if old.language != settings.language {
        crate::translate(app, &settings.language);
    }
    Ok(())
}

/// Opens a finished download. Files that could do harm are only opened once
/// the user has `confirmed`; until then the reason is returned.
fn open_file(app: &AppHandle, id: Id, confirmed: bool) -> Result<Option<Risk>> {
    let e = &app.state::<App>().engine;
    let item = e.item(id)?;
    if item.status != Status::Completed || !item.path().exists() {
        return Err(Error::NotFound);
    }
    let flagged = item.report.as_ref().is_some_and(Report::is_threat).then_some(Risk::Flagged);
    let danger = flagged.or(risk(&item.file_name)).filter(|_| !confirmed && e.settings().privacy.warn_risky);
    if danger.is_none() {
        app.opener().open_path(item.path().to_string_lossy(), None::<&str>).map_err(|_| Error::NotFound)?;
    }
    Ok(danger)
}

fn reveal_file(app: &AppHandle, id: Id) -> Result<()> {
    let item = app.state::<App>().engine.item(id)?;
    let found = [item.path(), item.part_path()].into_iter().find(|p| p.exists());
    let res = match found {
        Some(p) => app.opener().reveal_item_in_dir(p),
        None if item.dir.is_dir() => app.opener().open_path(item.dir.to_string_lossy(), None::<&str>),
        None => return Err(Error::NotFound),
    };
    res.map_err(|_| Error::NotFound)
}
