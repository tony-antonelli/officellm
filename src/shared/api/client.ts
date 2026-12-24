import { invoke } from '@tauri-apps/api/core';
import type { Account, AccountState, CiteCheck, CiteRequest, LearnSource, StudyItem, ErrorEntry, Suggestion, AppDownload, AppRelease, AppUpdateInfo, Agent, AgentDraft, DocType, AgentSession, AuthProvider, BuildState, BlameRange, ChangedFile, CloudProject, CloudVersionInfo, Comment, Page, TimelineEntry, Conversation, FileDiff, FileRef, FileStat, InstalledPlugin, InstalledSkill, EmailInvite, Invite, InviteInfo, Invitee, InvitePreview, MarketPlugin, PluginContributions, PluginOutcome, PluginScope, Llm, LogEntry, Manifest, MarketSkill, Members, Peer, ProjectCommand, Recent, RuntimeChoices, SetupItem, SharePreview, SkillScope, SavedSource, SourceFile, SyncRole, SyncStatus, Template, TemplatePreview, TurnOptions, PackageOpened, UiInfo, UiOutcome, VersionSummary, EventPage, Notices, NotifyPrefs, RuntimeStatus, ApiProtocol, ApiProvider, ApiProviders, OllamaSetup, MemoryUsage, ControlState } from '../types';

export const projectsApi = {
  listRecent: () => invoke<Recent[]>('list_recent'),
  importWord: (path: string, docx: string) => invoke<{ file: string; images: string[]; headings: number; tables: number; equations: number; checks: number }>('import_word', { path, docx }),
  removeRecent: (path: string) => invoke<void>('remove_recent', { path }),
  listTemplates: () => invoke<Template[]>('list_templates'),
  templatePreview: (id: string) => invoke<TemplatePreview | null>('template_preview', { id }),
  docTypes: () => invoke<DocType[]>('list_doc_types'),
  defaultParentDir: () => invoke<string>('default_parent_dir'),
  create: (a: { name: string; parent: string; llm: string; template: string; kind: string; docType?: string; description?: string }) =>
    invoke<{ path: string; manifest: Manifest }>('create_project', a),
  suggest: (path: string, refresh = false) => invoke<Suggestion[]>('suggest_extensions', { path, refresh }),
  open: (path: string) => invoke<Manifest>('open_project', { path }),
  apply: (path: string, op: ProjectCommand) => invoke<Manifest>('project_op', { path, op }),
  createConversation: (path: string, llm: string, purpose: string, learn = false) => invoke<Conversation>('create_conversation', { path, llm, purpose, learn }),
  verifyCitations: (path: string, cites: CiteRequest[]) => invoke<CiteCheck[]>('verify_citations', { path, cites }),
  openCitation: (path: string, cite: CiteRequest) => invoke<void>('open_citation', { path, cite }),
  learnQuestions: (path: string) => invoke<string[]>('learn_questions', { path }),
  learnSources: (path: string) => invoke<LearnSource[]>('learn_sources', { path }),
  studyList: (path: string) => invoke<StudyItem[]>('study_list', { path }),
  studyCreate: (path: string, req: { tool: string; title: string; source: string; prompt: string; llm: string }) =>
    invoke<StudyItem>('study_create', { path, ...req }),
  studyDelete: (path: string, id: string) => invoke<void>('study_delete', { path, id }),
  history: (path: string, conv: string) => invoke<LogEntry[]>('read_history', { path, conv }),
};

export type DocPicture = { data: string; width: number };

export const filesApi = {
  readPdf: (path: string) => invoke<ArrayBuffer>('read_pdf', { path }),
  sources: (path: string) => invoke<SourceFile[]>('read_tex_files', { path }),
  readSource: (path: string, file: string) => invoke<string>('read_source', { path, file }),
  writeSource: (path: string, file: string, text: string, base?: string) =>
    invoke<SavedSource | null>('write_source', { path, file, text, base }).then((saved) => saved ?? { text, merged: false, overlapped: false }),
  mergeSource: (file: string, base: string, mine: string, theirs: string) => invoke<string>('merge_source', { file, base, mine, theirs }),
  saveAttachment: (path: string, name: string, base64: string) => invoke<string>('save_attachment', { path, name, base64 }),
  exportPdf: (path: string, dest: string) => invoke<void>('export_pdf', { path, dest }),
  exportDocSource: (path: string, dest: string) => invoke<void>('export_doc_source', { path, dest }),
  exportDocPrepare: (path: string) => invoke<{ id: string; figures: string | null }>('export_doc_prepare', { path }),
  exportDocFinish: (id: string, format: 'docx' | 'md', pictures: DocPicture[], dest: string) =>
    invoke<string[]>('export_doc_finish', { id, format, pictures, dest }),
  exportSlidesPdf: (path: string, dest: string) => invoke<void>('export_slides_pdf', { path, dest }),
  exportSheetsXlsx: (path: string, dest: string) => invoke<void>('export_sheets_xlsx', { path, dest }),
  importSheets: (path: string, src: string) => invoke<string[]>('import_sheets', { path, src }),
  renameSheet: (path: string, index: number, name: string) => invoke<void>('rename_sheet', { path, index, name }),
  sortSheetRows: (path: string, sheet: number, col: number, descending: boolean, headerRows: number) =>
    invoke<void>('sort_sheet_rows', { path, sheet, col, descending, headerRows }),
  saveExport: (dest: string, data: string) => invoke<void>('save_export', { dest, data }),
  slideAssets: (path: string, files: string[]) => invoke<Record<string, string>>('slide_assets', { path, files }),
  stat: (paths: string[]) => invoke<FileStat[]>('file_info', { paths }),
  inspectPaths: (path: string, inputs: string[]) => invoke<FileStat[]>('inspect_paths', { path, inputs }),
};

export const controlApi = {
  state: () => invoke<ControlState>('control_state'),
  set: (a: { on?: boolean; name?: string }) => invoke<ControlState>('control_set', a),
  renew: () => invoke<ControlState>('control_renew'),
};

export const presentApi = {
  open: () => invoke<boolean>('present_open'),
  close: () => invoke<void>('present_close'),
};

export type RemoteRoom = { host: string; url: string; socket: string };

export const remoteApi = {
  open: () => invoke<RemoteRoom | null>('remote_open'),
};

export type ReelsTools = { ffmpeg: string | null; chrome: string | null; ffmpegManaged: boolean; chromeManaged: boolean; canInstall: boolean };

export type ReelStyle = { id: string; name: string; blurb: string; category: string; genre: string; technique: string[]; thumb: string };
export type VoiceTools = { python: string | null; plugin: boolean; managed: boolean; vieneu: boolean; kokoro: boolean; edge: boolean };

export const reelsApi = {
  tools: () => invoke<ReelsTools>('reels_tools'),
  install: () => invoke<ReelsTools>('reels_install'),
  bundle: (path: string) => invoke<string>('reels_bundle', { path }),
  video: (path: string) => invoke<string | null>('reels_video', { path }),
  saveVideo: (path: string, dest: string) => invoke<void>('reels_save_video', { path, dest }),
  export: (path: string) => invoke<string>('reels_export', { path }),
  voiceTools: (refresh = false) => invoke<VoiceTools>('reels_voice_tools', { refresh }),
  installVoice: () => invoke<VoiceTools>('reels_voice_install'),
  remix: (path: string) => invoke<string>('reels_remix', { path }),
  styles: () => invoke<ReelStyle[]>('reels_styles'),
  applyStyle: (path: string, id: string) => invoke<void>('reels_apply_style', { path, id }),
  voiceSample: (speaker: string, text: string) => invoke<string>('reels_voice_sample', { speaker, text }),
  cover: (path: string) => invoke<string | null>('reels_cover', { path }),
  thumbs: (path: string) => invoke<{ t: number; file: string }[]>('reels_thumbs', { path }),
  previewAudio: (path: string) => invoke<string | null>('reels_preview_audio', { path }),
};

export const buildApi = {
  watch: (path: string) => invoke<BuildState>('watch_project', { path }),
  unwatch: (path: string) => invoke<void>('unwatch_project', { path }),
  now: (path: string) => invoke<void>('build_now', { path }),
};

export const chatApi = {
  detectLlms: () => invoke<Llm[]>('detect_llms'),
  detectLlm: (id: string) => invoke<Llm>('detect_llm', { id }),
  runtimeStatus: (id: string) => invoke<RuntimeStatus>('runtime_status', { id }),
  runtimeInstall: (id: string) => invoke<RuntimeStatus>('runtime_install', { id }),
  runtimeLogin: (id: string) => invoke<RuntimeStatus>('runtime_login', { id }),
  apiProviders: () => invoke<ApiProviders>('api_providers'),
  apiProviderModels: (protocol: ApiProtocol, baseUrl: string, key?: string, id?: string) => invoke<string[]>('api_provider_models', { protocol, baseUrl, key, id }),
  apiProviderSave: (provider: ApiProvider, key?: string) => invoke<ApiProvider>('api_provider_save', { provider, key }),
  apiProviderRemove: (id: string) => invoke<void>('api_provider_remove', { id }),
  freeEnable: () => invoke<void>('free_enable'),
  ollamaSetup: () => invoke<OllamaSetup>('ollama_setup'),
  ollamaModels: (baseUrl: string) => invoke<string[]>('ollama_models', { baseUrl }),
  ollamaSave: (setup: OllamaSetup) => invoke<void>('ollama_save', { setup }),
  send: (a: { path: string; conv: string; prompt: string; files: FileRef[]; display: unknown; options?: TurnOptions }) => invoke<void>('chat_send', a),
  choices: (llm: string) => invoke<RuntimeChoices>('llm_choices', { llm }),
  answerPermission: (a: { conv: string; id: string; behavior: 'allow' | 'deny'; always: boolean }) => invoke<void>('chat_permission', a),
  stop: (conv: string) => invoke<void>('chat_stop', { conv }),
  running: () => invoke<string[]>('chat_running'),
};

export const historyApi = {
  list: (path: string) => invoke<VersionSummary[]>('history_list', { path }),
  files: (path: string, id: string, againstCurrent: boolean) => invoke<ChangedFile[]>('history_files', { path, id, againstCurrent }),
  diff: (path: string, id: string, file: string, againstCurrent: boolean) => invoke<FileDiff>('history_diff', { path, id, file, againstCurrent }),
  checkpoint: (path: string, label: string) => invoke<VersionSummary | null>('history_checkpoint', { path, label }),
  restore: (path: string, id: string, file?: string) => invoke<VersionSummary>('history_restore', { path, id, file: file ?? null }),
  openPdf: (path: string, id: string) => invoke<void>('history_open_pdf', { path, id }),
};

export const accountApi = {
  state: () => invoke<AccountState>('account_state'),
  finishOnboarding: () => invoke<AccountState>('account_finish_onboarding'),
  resetSettings: () => invoke<AccountState>('reset_settings'),
  login: (provider: AuthProvider) => invoke<Account>('account_login', { provider }),
  cancelLogin: () => invoke<void>('account_cancel_login'),
  refresh: () => invoke<Account | null>('account_refresh'),
  logout: () => invoke<void>('account_logout'),
};

export type LinkShare = {
  enabled: boolean; token: string | null; url: string | null; createdAt: number | null;
  build: { kind: 'pdf' | 'html'; hash: string; size: number; builtAt: number } | null;
};
export type ShareAccess = { projectId: string | null; role: SyncRole | null; name: string; kind: string };

export const syncApi = {
  status: (path: string) => invoke<SyncStatus>('sync_status', { path }),
  link: (path: string) => invoke<SyncStatus>('sync_link', { path }),
  preview: (path: string) => invoke<SharePreview>('sync_preview', { path }),
  share: (path: string, include: string[]) => invoke<SyncStatus>('sync_share', { path, include }),
  updateShared: (path: string, include: string[]) => invoke<SyncStatus>('sync_update_shared', { path, include }),
  unlink: (path: string) => invoke<SyncStatus>('sync_unlink', { path }),
  pause: (path: string, on: boolean) => invoke<SyncStatus>('sync_pause', { path, on }),
  fork: (path: string) => invoke<string>('sync_fork', { path }),
  now: (path: string) => invoke<SyncStatus>('sync_now', { path }),
  watch: (path: string) => invoke<void>('sync_watch', { path }),
  poke: (path: string) => invoke<void>('sync_poke', { path }),
  focus: (path: string, file: string | null, line: number, page = 0) => invoke<void>('sync_focus', { path, file, line, page }),
  people: (path: string) => invoke<Peer[]>('sync_people', { path }),
  cloud: () => invoke<CloudProject[]>('sync_cloud_list'),
  clone: (id: string, parent: string, key: string) => invoke<string>('sync_clone', { id, parent, key }),
  accept: (token: string, parent: string, key: string) => invoke<string>('sync_accept', { token, parent, key }),
  versions: (path: string, offset: number, limit: number) => invoke<Page<CloudVersionInfo>>('sync_versions', { path, offset, limit }),
  versionFiles: (path: string, id: string) => invoke<ChangedFile[]>('sync_version_files', { path, id }),
  versionDiff: (path: string, id: string, file: string) => invoke<FileDiff>('sync_version_diff', { path, id, file }),
  versionRestore: (path: string, id: string, file?: string) => invoke<void>('sync_version_restore', { path, id, file: file ?? null }),
  blame: (path: string, file: string) => invoke<BlameRange[]>('sync_blame', { path, file }),
  timeline: (path: string, offset: number, limit: number) => invoke<Page<TimelineEntry>>('sync_timeline', { path, offset, limit }),
  members: (path: string) => invoke<Members>('sync_members', { path }),
  events: (path: string, before?: number, kind?: string, limit = 40) => invoke<EventPage>('sync_events', { path, before, kind, limit }),
  invite: (path: string, role: SyncRole) => invoke<Invite>('sync_invite', { path, role }),
  setRole: (path: string, user: string, role: SyncRole) => invoke<Members>('sync_set_role', { path, user, role }),
  removeMember: (path: string, user: string) => invoke<Members>('sync_remove_member', { path, user }),
  invites: (path: string) => invoke<InviteInfo[]>('sync_invites', { path }),
  invitee: (path: string, email: string) => invoke<Invitee>('sync_invitee', { path, email }),
  inviteEmail: (path: string, email: string, role: SyncRole) => invoke<EmailInvite>('sync_invite_email', { path, email, role }),
  invitePreview: (token: string) => invoke<InvitePreview>('sync_invite_preview', { token }),
  revokeInvite: (path: string, invite: string) => invoke<InviteInfo[]>('sync_revoke_invite', { path, invite }),
  seen: (id: string) => invoke<void>('sync_seen', { id }),
  comments: (path: string, file?: string | null) => invoke<Comment[]>('sync_comments', { path, file: file ?? null }),
  commentAdd: (path: string, file: string, line: number, quote: string, body: string) => invoke<Comment>('sync_comment_add', { path, file, line, quote, body }),
  commentEdit: (path: string, comment: string, body?: string, resolved?: boolean) =>
    invoke<Comment>('sync_comment_edit', { path, comment, body: body ?? null, resolved: resolved ?? null }),
  commentDelete: (path: string, comment: string) => invoke<void>('sync_comment_delete', { path, comment }),
  commentReply: (path: string, parent: string, body: string) => invoke<Comment>('sync_comment_reply', { path, parent, body }),
  commentReact: (path: string, comment: string, emoji: string) => invoke<Comment>('sync_comment_react', { path, comment, emoji }),
  notifications: () => invoke<Notices>('sync_notifications'),
  notificationsRead: (ids?: string[]) => invoke<void>('sync_notifications_read', { ids: ids ?? null }),
  pendingLinks: () => invoke<string[]>('pending_links'),
  linkShare: (path: string) => invoke<LinkShare>('sync_link_share', { path }),
  setLinkShare: (path: string, on: boolean) => invoke<LinkShare>('sync_set_link_share', { path, on }),
  shareAccess: (token: string) => invoke<ShareAccess>('share_access', { token }),
  shareFile: (token: string) => invoke<ArrayBuffer>('share_file', { token }),
  notifyPrefs: (email?: boolean) => invoke<NotifyPrefs>('sync_notify_prefs', { email: email ?? null }),
};

export type AgentCommand = { name: string; description: string; hint: string; project: boolean };

export const agentsApi = {
  commands: (llm: string, path?: string) => invoke<AgentCommand[]>('agent_commands', { llm, path: path ?? null }),
  expandCommand: (llm: string, name: string, args: string, path?: string) => invoke<string | null>('agent_command_expand', { llm, name, args, path: path ?? null }),
  list: () => invoke<Agent[]>('agents_list'),
  save: (draft: AgentDraft) => invoke<Agent>('agent_save', { draft }),
  remove: (id: string) => invoke<void>('agent_delete', { id }),
  reset: (id: string) => invoke<Agent>('agent_reset', { id }),
  sessions: (path: string) => invoke<AgentSession[]>('agent_sessions', { path }),
  session: (path: string, conv: string) => invoke<AgentSession | null>('conversation_session', { path, conv }),
  assign: (path: string, conv: string, agent: string) => invoke<AgentSession>('conversation_set_agent', { path, conv, agent }),
};

export const skillsApi = {
  list: (scope: SkillScope, path?: string) => invoke<InstalledSkill[]>('skills_list', { scope, path: path ?? null }),
  market: (query: string) => invoke<MarketSkill[]>('skills_market', { query }),
  install: (id: string, scope: SkillScope, path?: string) => invoke<InstalledSkill>('skill_install', { id, scope, path: path ?? null }),
  import: (from: string, scope: SkillScope, path?: string) => invoke<InstalledSkill[]>('skill_import', { from, scope, path: path ?? null }),
  remove: (name: string, scope: SkillScope, path?: string) => invoke<void>('skill_remove', { name, scope, path: path ?? null }),
};

export const pluginsApi = {
  list: (scope: PluginScope, path?: string) => invoke<InstalledPlugin[]>('plugins_list', { scope, path: path ?? null }),
  market: (query: string) => invoke<MarketPlugin[]>('plugins_market', { query }),
  contributions: (path?: string) => invoke<PluginContributions>('plugins_contributions', { path: path ?? null }),
  install: (id: string, scope: PluginScope, path?: string) => invoke<InstalledPlugin>('plugin_install', { id, scope, path: path ?? null }),
  installLocal: (from: string, scope: PluginScope, path?: string) => invoke<InstalledPlugin>('plugin_install_local', { from, scope, path: path ?? null }),
  repair: (name: string, scope: PluginScope, path?: string) => invoke<InstalledPlugin>('plugin_repair', { name, scope, path: path ?? null }),
  remove: (name: string, scope: PluginScope, path?: string) => invoke<void>('plugin_remove', { name, scope, path: path ?? null }),
  setEnabled: (name: string, scope: PluginScope, enabled: boolean, path?: string) =>
    invoke<InstalledPlugin>('plugin_set_enabled', { name, scope, enabled, path: path ?? null }),
  trust: (name: string, scope: PluginScope, path?: string) => invoke<InstalledPlugin>('plugin_trust', { name, scope, path: path ?? null }),
  run: (name: string, scope: PluginScope, command: string, path?: string, file?: string) =>
    invoke<PluginOutcome>('plugin_run', { name, scope, command, path: path ?? null, file: file ?? null }),
};

export const setupApi = {
  prepare: (llm: string) => invoke<SetupItem[]>('setup_prepare', { llm }),
  assistant: (llm: string) => invoke<{ path: string; manifest: Manifest }>('assistant_dir', { llm }),
};

export const uiApi = {
  ready: () => invoke<boolean>('ui_ready'),
  info: () => invoke<UiInfo>('ui_info'),
  check: () => invoke<UiOutcome>('ui_check'),
  apply: () => invoke<boolean>('ui_apply'),
};

export const appUpdateApi = {
  info: () => invoke<AppUpdateInfo>('app_update_info'),
  check: () => invoke<AppRelease | null>('app_update_check'),
  install: () => invoke<void>('app_update_install'),
  download: () => invoke<AppDownload | null>('app_download_latest'),
};

export const packagesApi = {
  open: (path: string, force = false) => invoke<PackageOpened>('package_open', { path, force }),
  export: (path: string, dest: string, thumbnail?: string | null) => invoke<void>('package_export', { path, dest, thumbnail: thumbnail ?? null }),
  preview: (path: string, thumbnail: string) => invoke<void>('package_preview', { path, thumbnail }),
  source: (path: string) => invoke<string | null>('package_source', { path }),
  pending: () => invoke<string[]>('package_pending'),
  adopt: (path: string) => invoke<string>('package_adopt', { path }),
};

export const memoryApi = {
  usage: () => invoke<MemoryUsage | null>('memory_usage'),
  collect: () => invoke<void>('memory_collect'),
};

export const devApi = {
  errors: () => invoke<ErrorEntry[]>('dev_errors'),
  clear: () => invoke<void>('dev_clear_errors'),
  report: (source: string, message: string, detail?: string) => invoke<void>('dev_report_error', { source, message, detail }),
  file: () => invoke<string | null>('dev_error_file'),
};
