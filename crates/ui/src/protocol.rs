//! What the window and the program behind it say to each other: one JSON value
//! per line over the pipes between the two processes. Nobody else can listen.

use downdraft_engine::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Requests of the window.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Ask {
    Load,
    /// The first picture has been drawn.
    Ready,
    Focus {
        on: bool,
    },
    SetFocus {
        on: bool,
    },
    SetTags {
        ids: Vec<Id>,
        tags: Vec<String>,
    },
    SetPriority {
        ids: Vec<Id>,
        priority: Priority,
    },
    FinishRecording {
        ids: Vec<Id>,
    },
    Unpack {
        ids: Vec<Id>,
    },
    History,
    Summary {
        since: i64,
    },
    ExportHistory {
        csv: bool,
    },
    ForgetHistory {
        numbers: Vec<u64>,
    },
    ClearHistory,
    HostProfiles,
    ClearHosts,
    Availability {
        url: String,
        source: Option<String>,
    },
    Diagnose {
        route: Route,
    },
    ExportBackup {
        password: String,
    },
    UpdateVideoTool,
    Boost {
        minutes: u32,
    },
    DiskSpace,
    PreviewBackup {
        text: String,
    },
    ImportBackup {
        text: String,
        password: String,
    },
    /// The window goes away. Its place is kept for the next one.
    Closing {
        place: Option<String>,
    },
    Probe {
        download: Box<NewDownload>,
    },
    Expand {
        text: String,
    },
    Add {
        downloads: Vec<NewDownload>,
        start: bool,
    },
    Pause {
        ids: Vec<Id>,
    },
    Resume {
        ids: Vec<Id>,
    },
    Restart {
        ids: Vec<Id>,
    },
    Remove {
        ids: Vec<Id>,
        files: bool,
    },
    SetUrl {
        id: Id,
        url: String,
    },
    SetLogin {
        id: Id,
        username: String,
        password: String,
    },
    Configure {
        id: Id,
        limit: u64,
        connections: Option<u32>,
    },
    MoveToQueue {
        ids: Vec<Id>,
        queue: String,
    },
    Prioritize {
        ids: Vec<Id>,
    },
    SendTo {
        ids: Vec<Id>,
        destination: String,
    },
    SetSeeding {
        ids: Vec<Id>,
        on: bool,
    },
    SaveQueue {
        queue: Queue,
    },
    RemoveQueue {
        id: String,
    },
    SetQueueRunning {
        id: String,
        running: bool,
    },
    SetSettings {
        settings: Box<Settings>,
    },
    SetSecret {
        key: String,
        value: String,
    },
    AcceptTerms,
    Interfaces,
    CheckRoute {
        route: Route,
    },
    CheckNews {
        server: NewsServer,
    },
    InstallComponent {
        id: String,
    },
    RemoveComponent {
        id: String,
    },
    AccountInfo {
        account: String,
    },
    Library {
        account: String,
    },
    RemoteFiles {
        account: String,
        id: String,
    },
    FetchFromLibrary {
        account: String,
        id: String,
        files: Option<Vec<usize>>,
    },
    DeleteFromLibrary {
        account: String,
        id: String,
    },
    EditLibrary {
        account: String,
        id: String,
        name: Option<String>,
        tags: Option<Vec<String>>,
        airlocked: Option<bool>,
    },
    ControlLibrary {
        account: String,
        id: String,
        operation: String,
    },
    RemoteMagnet {
        account: String,
        id: String,
    },
    RemoteLink {
        account: String,
        reference: String,
    },
    IsCached {
        account: String,
        url: String,
        source: Option<String>,
    },
    Feeds {
        account: String,
    },
    AddFeed {
        account: String,
        feed: Feed,
    },
    ControlFeed {
        account: String,
        id: String,
        operation: String,
    },
    StartSignIn {
        provider: String,
    },
    FinishSignIn {
        provider: String,
        account: String,
        code: String,
    },
    SignInStorage {
        destination: String,
    },
    CheckStorage {
        destination: String,
    },
    ForgetStorage {
        destination: String,
    },
    CheckReputationKey,
    /// Trackers of one torrent, or those for all of them.
    Trackers {
        id: Option<Id>,
    },
    SetTrackers {
        id: Option<Id>,
        list: Vec<String>,
    },
    Detail {
        id: Id,
    },
    Logo {
        id: Id,
    },
    ClearLogos,
    Search {
        indexer: String,
        query: String,
        topic: Topic,
    },
    TestIndexer {
        indexer: String,
    },
    Grab {
        indexer: String,
        release: Release,
    },
    /// Opens the player for a download or for a file in the cloud.
    Play {
        id: Id,
        file: Option<usize>,
    },
    PlayCloud {
        account: String,
        reference: String,
        name: String,
    },
    OpenFile {
        id: Id,
        confirmed: bool,
    },
    RevealFile {
        id: Id,
    },
    OpenUrl {
        url: String,
    },
    ChooseDefaults,
    InstallExtension {
        browser: String,
    },
    FinishAction {
        action: FinishAction,
    },
    CheckUpdate,
    InstallUpdate,
}

/// Lines from the window.
#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    pub ask: Ask,
}

/// Lines to the window.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Line {
    Answer(u64, Result<Value, Failure>),
    Engine(Box<Event>),
    /// Something has been missed, load everything again.
    Resync,
    /// Downloads from outside that need a decision.
    Offer(Vec<NewDownload>),
    Clipboard(Vec<String>),
    /// Downloads from outside have been started, said in one sentence.
    Added(String),
    Update(UpdateState),
    /// Come to the front.
    Show,
    Close,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdateState {
    /// A newer version, if there is one.
    pub version: Option<String>,
    pub notes: String,
    /// Downloaded and verified.
    pub ready: bool,
    /// Without an installation there is nothing to replace.
    pub portable: bool,
}

/// An optional program and whether it is there.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub license: String,
    pub size: u64,
    pub installed: bool,
    pub external: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Loaded {
    pub items: Vec<Item>,
    pub queues: Vec<Queue>,
    pub settings: Settings,
    /// Names of the keys and passwords that are set, never their values.
    pub secrets: Vec<String>,
    pub version: String,
    pub has_scanner: bool,
    pub tools: Vec<Tool>,
    pub update: UpdateState,
    /// Focus mode is on, by hand or on its own.
    pub focused: bool,
    /// Seconds a boost still lasts.
    pub boost: u64,
}
