export type EntryKind = 'file' | 'folder' | 'project';
export type ResourceKind = 'image' | 'link' | 'file';

export type Truth = { id: string; path: string; kind: EntryKind; description: string; added: number; inactive?: boolean; label?: string };
export type Resource = { id: string; kind: ResourceKind; path: string; url: string; title: string; description: string; added: number };
export type Conversation = {
  id: string; title: string; purpose: string; llm: string; sessionId: string;
  created: number; updated: number; pinned: boolean; archived: boolean; last: string; learn?: boolean;
};
export type CiteRequest = { src: string; loc: string; quote: string };
export type CiteCheck = { ok: boolean; found: boolean; file: string; name: string; rel: string; page: number | null; line: number | null };
export type LearnSource = { name: string; path: string; document: boolean };
export type StudyItem = {
  id: string; tool: string; title: string; source: string; prompt: string; created: number;
  status: 'running' | 'done' | 'failed'; text: string; error: string;
};
export type Suggestion = { kind: 'skill' | 'plugin'; id: string; title: string; reason?: string };
export type Manifest = {
  version: number; id: string; name: string; kind: string; llm: string; template: string; docTypes?: string[]; main: string; created: number;
  description?: string; suggestions?: Suggestion[];
  truth: Truth[]; resources: Resource[]; conversations: Conversation[];
};

export type Access = 'plan' | 'edit' | 'auto' | 'full';
export type TurnOptions = { model: string | null; effort: string | null; access: Access | null };
export type ModelChoice = { id: string; name: string; efforts: string[] };
export type RuntimeChoices = { models: ModelChoice[]; efforts: string[]; access: Access[]; defaultAccess: Access | null };
export type SetupItem = { id: string; status: 'ok' | 'fixed' | 'missing'; detail: string };
export type Recent = { path: string; name: string; kind: string; llm: string; opened: number; exists: boolean; hasPdf: boolean; package?: string };
export type Template = { id: string; name: string; description: string; kind: string; main: string; docTypes: string[]; version: string; source: 'market' | 'bundled' | string; skills?: string[] };
export type TemplatePreview = { theme: string; slides: string[] };
export type DocType = { id: string; kind: string; label: { vi: string; en: string }; hint: { vi: string; en: string } };
export type Llm = { id: string; name: string; available: boolean; supported: boolean; path: string; version: string; hint: string; notice?: string };
export type FileStat = { path: string; exists: boolean; isDir: boolean; size: number };
export type SourceFile = { file: string; text: string };
export type SavedSource = { text: string; merged: boolean; overlapped: boolean };

export type BuildStatus = 'idle' | 'building' | 'ok' | 'error';
export type BuildState = {
  project: string; status: BuildStatus; version: number; errors: string[]; log: string;
  startedAt: number; finishedAt: number; durationMs: number; reason: string;
};

export type FileRef = { path: string; name: string; mime?: string };

export type ProjectCommand =
  | { op: 'rename'; name: string }
  | { op: 'setLlm'; llm: string }
  | { op: 'setDescription'; description: string }
  | { op: 'dismissSuggestion'; kind: string; id: string }
  | { op: 'addTruth'; paths: string[]; description: string }
  | { op: 'updateTruth'; id: string; description: string }
  | { op: 'removeTruth'; id: string }
  | { op: 'attachTruth'; id: string; path: string }
  | { op: 'addResourceFiles'; paths: string[]; title: string; description: string }
  | { op: 'addResourceLink'; url: string; title: string; description: string }
  | { op: 'updateResource'; id: string; title: string; description: string }
  | { op: 'removeResource'; id: string }
  | { op: 'updateConversation'; id: string; title?: string; pinned?: boolean; archived?: boolean }
  | { op: 'deleteConversation'; id: string };

export type ChatEvent =
  | { k: 'start' }
  | { k: 'session'; id: string }
  | { k: 'text_start' }
  | { k: 'text_delta'; text: string }
  | { k: 'text_end' }
  | { k: 'thinking_start' }
  | { k: 'thinking_delta'; text: string }
  | { k: 'thinking_end' }
  | { k: 'thinking'; text: string }
  | { k: 'assistant'; text: string }
  | { k: 'tool'; id: string; name: string; input: any }
  | { k: 'tool_result'; id: string; text: string; isError: boolean; images: string[] }
  | { k: 'permission'; id: string; tool: string; input: any; description: any }
  | { k: 'permission_resolved'; id: string; behavior: 'allow' | 'deny'; always: boolean }
  | { k: 'meta'; text: string }
  | { k: 'usage'; input: number; cacheRead: number; cacheWrite: number; output: number }
  | { k: 'error'; text: string }
  | { k: 'end'; code: number | null; stderr: string };

export type LogEntry = { kind: string; [key: string]: any };

export type Origin = 'manual' | 'before_ai' | 'after_ai' | 'auto' | 'before_restore' | 'restore' | 'before_sync' | 'sync';
export type SyncPhase = 'off' | 'signed_out' | 'idle' | 'syncing' | 'offline' | 'conflict' | 'read_only' | 'paused' | 'error';
export type SyncRole = 'owner' | 'editor' | 'commenter' | 'viewer';
export type SyncStatus = {
  project: string; phase: SyncPhase; cloudId: string | null; role: SyncRole | null;
  lastSync: number; conflicts: string[]; message: string; incoming: Incoming[]; joining: boolean;
};
export type ProjectEvent = {
  id: number; at: number; actor: Author | null; kind: string; target: string; title: string;
  version: string | null; detail: Record<string, unknown>;
};
export type EventPage = { events: ProjectEvent[]; more: boolean };
export type Incoming = { path: string; files: number; bytes: number };
export type CloudProject = { id: string; name: string; kind: string; head: string | null; role: SyncRole; owner: string | null; updatedAt: number; unread?: boolean };
export type Member = { id: string; name: string; email: string | null; avatarUrl: string | null; role: SyncRole; addedAt: number };
export type Members = { role: SyncRole; members: Member[] };
export type ExternalItem = {
  id: string; source: 'truth' | 'resource'; name: string; path: string;
  kind: 'file' | 'folder' | 'project'; exists: boolean; files: number; bytes: number; shared: boolean;
};
export type SharePreview = { files: number; bytes: number; limit: number; resourceLimit: number; external: ExternalItem[] };
export type Peer = { id: string; name: string; avatarUrl: string | null; device: string; file: string | null; line: number; page?: number; since: number };
export type Presence = { project: string; people: Peer[] };
export type Invite = { id: string; token: string; role: SyncRole; expiresAt: number };
export type InviteInfo = {
  id: string; role: SyncRole; uses: number; createdBy: string; createdAt: number; expiresAt: number; expired: boolean;
  email?: string | null; acceptedAt?: number | null; inviteeName?: string | null; inviteeAvatar?: string | null;
};
export type Invitee = { email: string; user: { id: string; name: string; avatarUrl: string | null } | null; role: SyncRole | 'owner' | null; pending: boolean };
export type EmailInvite = { id: string; email: string; role: SyncRole; expiresAt: number; mailed: boolean };
export type InvitePreview = {
  projectId: string; projectName: string; projectKind: string; role: SyncRole;
  inviter: { name: string; avatarUrl: string | null }; email: string | null; expiresAt: number;
  expired: boolean; member: boolean; match: boolean;
};
export type Comment = {
  id: string; author: Author; parentId: string | null; path: string; line: number; quote: string; body: string;
  mentions: Mention[]; reactions: Reaction[]; resolved: boolean; createdAt: number; updatedAt: number;
};
export type Mention = { kind: 'user' | 'agent'; id: string; name: string };
export type Reaction = { emoji: string; count: number; mine: boolean; users: Author[] };
export type NotifyKind = 'mention' | 'reply' | 'comment' | 'reaction';
export type Notice = {
  id: string; kind: NotifyKind; projectId: string | null; projectName: string; commentId: string | null;
  actor: Author | null; path: string | null; excerpt: string; read: boolean; createdAt: number;
};
export type Notices = { unread: number; items: Notice[] };
export type NotifyPrefs = { email: boolean; mailer: boolean };
export type VersionSummary = {
  id: string; at: number; origin: Origin; label: string; conv: string | null; author: Author | null;
  fileCount: number; hasPdf: boolean; changes: { added: number; modified: number; removed: number };
};
export type Author = { id: string; name: string };
export type CloudVersionInfo = { id: string; at: number; author: Author | null; message: string; fileCount: number; current: boolean };
export type Page<T> = { items: T[]; more: boolean };
export type Stamp = { version: string | null; author: Author | null; at: number };
export type BlameRange = Stamp & { start: number; end: number };
export type TimelineFile = { path: string; change: 'added' | 'modified' | 'removed'; added: number; removed: number; firstLine: number | null; preview: DiffLine[] };
export type TimelineEntry = { id: string; parent: string | null; at: number; author: Author | null; message: string; current: boolean; files: TimelineFile[]; more: number };
export type ChangedFile = { path: string; change: 'added' | 'modified' | 'removed' };
export type DiffLine = { kind: 'same' | 'add' | 'del' | 'gap'; old: number | null; new: number | null; text: string };
export type FileDiff = { path: string; binary: boolean; lines: DiffLine[]; added: number; removed: number };

export type AuthProvider = 'google' | 'github';
export type Account = { id: string; name: string; email: string | null; avatarUrl: string | null; provider: AuthProvider | string };
export type AccountState = { onboarded: boolean; account: Account | null; server: string };

export type Agent = {
  id: string; name: string; description: string; runtime: string | null;
  instructions: string; skills: string[]; builtin: boolean; created: number; updated: number;
};
export type AgentDraft = {
  id?: string | null; name: string; description: string; runtime: string | null; instructions: string; skills: string[];
};
export type SessionStatus = 'idle' | 'running' | 'failed';
export type AgentSession = {
  id: string; project: string; conversation: string; agentId: string; runtime: string; host: string;
  runtimeSession: string; status: SessionStatus; created: number; updated: number;
};

export type SkillScope = 'global' | 'project';
export type PluginScope = SkillScope;
export type PluginSource = { id: string; version: string; platform: string; installed: number };
export type PluginCounts = { skills: number; commands: number; menus: number; panels: number; binaries: number };
export type InstalledPlugin = {
  name: string; title: string; version: string; description: string; author: string; scope: PluginScope; path: string;
  source: PluginSource | null; enabled: boolean; trusted: boolean; problems: string[]; missing: string[]; counts: PluginCounts;
};
export type MarketPlugin = {
  id: string; title: string; summary: string; description: string; version: string; tags: string[]; languages: string[];
  platforms: string[]; author: string; size: number; files: number; updatedAt: number;
};
export type PluginMenuItem = { command: string | null; separator: boolean };
export type PluginCommand = { plugin: string; scope: PluginScope; id: string; title: string; description: string; when: 'project' | 'always' };
export type PluginMenu = { plugin: string; scope: PluginScope; id: string; title: string; items: PluginMenuItem[] };
export type PluginPanel = { plugin: string; scope: PluginScope; id: string; title: string; entry: string };
export type PluginContributions = { menus: PluginMenu[]; commands: PluginCommand[]; panels: PluginPanel[]; untrusted: InstalledPlugin[] };
export type PluginOutcome =
  | { kind: 'exec'; code: number | null; stdout: string; stderr: string; timedOut: boolean; millis: number }
  | { kind: 'prompt'; text: string }
  | { kind: 'panel'; panel: string };
export type SkillSource = { id: string; version: string; installed: number };
export type InstalledSkill = { name: string; description: string; scope: SkillScope; path: string; source: SkillSource | null; languages?: string[] };
export type MarketSkill = {
  id: string; title: string; summary: string; description: string; version: string; tags: string[]; docTypes?: string[]; languages?: string[];
  author: string; size: number; files: number; sha256: string; updatedAt: number;
};

export type UiBundle = { id: string; version: string };
export type UiInfo = { enabled: boolean; channel: string; appVersion: string; bundle: UiBundle | null; staged: UiBundle | null; pending: boolean };
export type UiOutcome = 'disabled' | 'upToDate' | 'skipped' | 'staged' | 'applied';
export type UiNotice = { version: string | null; message: string; force: boolean };
export type AppRelease = { version: string; current: string; notes: string };
export type AppDownload = { version: string; current: string; notes: string; name: string; url: string; size: number };
export type AppUpdateInfo = { enabled: boolean; current: string; available: AppRelease | null };
export type AppUpdateProgress = { done: number; total: number | null };

export type PackageOpened = { status: 'ready'; path: string; source: string } | { status: 'locked'; source: string; holder: string };
export type PackageEvent = { work: string; source: string; state: 'saved' | 'conflict' | 'error'; at: number; message: string };

export type FetchStage = 'invite' | 'project' | 'prepare' | 'done';

export interface FetchProgress {
  key: string;
  stage: FetchStage;
  name: string;
  done: number;
  total: number;
  bytes: number;
}

export type TransferKind = 'remove' | 'copy' | 'upload' | 'download' | 'idle';

export interface Transfer {
  project: string;
  kind: TransferKind;
  item: string | null;
  path: string;
  done: number;
  total: number;
  bytes: number;
}
export type RuntimeStatus = { id: string; path: string | null; managed: boolean; canInstall: boolean; loggedIn: boolean | null };
export type PluginProgress = { name: string; scope: PluginScope; done: number; total: number };
export type ApiProtocol = 'openai' | 'anthropic';
export type ApiProvider = { id: string; preset: string; name: string; protocol: ApiProtocol; baseUrl: string; models: string[] };
export type ApiProviderView = ApiProvider & { label: string; hasKey: boolean };
export type ApiPreset = { id: string; name: string; protocol: ApiProtocol; baseUrl: string; model: string; keyUrl: string };
export type ApiProviders = { providers: ApiProviderView[]; presets: ApiPreset[]; installed: boolean };
export type OllamaSetup = { baseUrl: string; model: string };
export type RuntimeProgress = { id: string; stage: 'resolve' | 'download' | 'extract' | 'done'; done: number; total: number };

export type ErrorEntry = {
  at: number;
  last: number;
  count: number;
  source: string;
  message: string;
  detail: string;
  version: string;
  os: string;
};

export type MemoryPart = 'app' | 'view' | 'graphics' | 'ai' | 'build' | 'other';
export type MemoryUsage = { total: number; parts: { part: MemoryPart; bytes: number; count: number }[] };

export type ControlStatus = 'off' | 'signin' | 'connecting' | 'online' | 'offline';
export type ControlState = { enabled: boolean; status: ControlStatus; name: string; link: string | null; phones: number };
