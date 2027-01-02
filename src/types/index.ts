export interface MeetingSummary {
  id: string;
  title: string;
  createdAt: string;
  updatedAt: string;
  durationSecs: number;
  status: string;
  localOnly: boolean;
  sourceType: string;
  preview: string;
  speakerCount: number;
  tags: string[];
  folderId: string | null;
  isPinned: boolean;
}

export interface Folder {
  id: string;
  name: string;
  color: string;
  defaultTemplateId: string | null;
  meetingCount: number;
  createdAt: string;
  updatedAt: string;
}

export interface NoteRevision {
  id: string;
  meetingId: string;
  content: string;
  templateId: string;
  source: string;
  createdAt: string;
}

export interface LibraryFilter {
  folderId?: string;
  tag?: string;
  fromDate?: string;
  toDate?: string;
}

export interface GlossaryTerm {
  id: string;
  wrongPattern: string;
  replacement: string;
  caseSensitive: boolean;
  createdAt: string;
}

export interface GlossaryTermInput {
  id?: string | null;
  wrongPattern: string;
  replacement: string;
  caseSensitive?: boolean;
}

export interface ApplyGlossaryResult {
  meeting: MeetingDetail;
  updatedCount: number;
}

export type TranscriptExportFormat = "srt" | "vtt" | "txt";

export interface Speaker {
  id: string;
  meetingId: string;
  speakerKey: string;
  displayName: string;
  color: string;
  suggestedSpeakerName?: string | null;
  suggestedConfidence?: number | null;
}

export interface VoiceProfile {
  id: string;
  displayName: string;
  sampleCount: number;
  updatedAt: string;
}

export interface TranscriptSegment {
  id: string;
  meetingId: string;
  channel: string;
  speakerKey: string;
  startMs: number;
  endMs: number;
  text: string;
  isFinal: boolean;
  pass: string;
}

export interface QaMessage {
  id: string;
  meetingId: string;
  role: "user" | "assistant" | string;
  content: string;
  createdAt: string;
}

export interface LibraryCitation {
  meetingId: string;
  meetingTitle: string;
  startMs: number | null;
  kind: string;
}

export interface LibraryQaMessage {
  id: string;
  role: "user" | "assistant" | string;
  content: string;
  citations: LibraryCitation[];
  createdAt: string;
}

export interface SemanticHit {
  meetingId: string;
  meetingTitle: string;
  snippet: string;
  startMs: number | null;
  kind: string;
}

export interface MeetingBookmark {
  id: string;
  meetingId: string;
  timestampMs: number;
  label: string;
  createdAt: string;
}

export interface MeetingDetail {
  id: string;
  title: string;
  createdAt: string;
  updatedAt: string;
  durationSecs: number;
  status: string;
  audioPath: string | null;
  localOnly: boolean;
  language: string;
  summaryLanguage: string;
  templateId: string;
  manualNotes: string;
  enhancedNotes: string;
  sourceType: string;
  tags: string[];
  folderId: string | null;
  isPinned: boolean;
  speakers: Speaker[];
  segments: TranscriptSegment[];
  qaMessages: QaMessage[];
  actionItems: ActionItem[];
  calendarEventId: string | null;
  bookmarks: MeetingBookmark[];
}

export interface CalendarEvent {
  id: string;
  title: string;
  startAt: string;
  endAt: string;
  attendees: string[];
  location: string | null;
  url: string | null;
  source: string;
  externalId: string;
  createdAt: string;
}

export interface MeetingBrief {
  meeting: MeetingSummary;
  openActionItems: ActionItem[];
}

export interface ActionItem {
  id: string;
  meetingId: string;
  title: string;
  ownerSpeakerKey: string | null;
  ownerName: string | null;
  dueDate: string | null;
  status: string;
  evidenceStartMs: number | null;
  source: string;
  createdAt: string;
  updatedAt: string;
}

export interface ActionItemWithMeeting extends ActionItem {
  meetingTitle: string;
  meetingCreatedAt: string;
}

export interface AudioImportProgressPayload {
  jobId: string;
  fileName: string;
  stage: "decoding" | "completed" | "error" | string;
  percent: number;
}

export interface BookmarkAddedPayload {
  meetingId: string;
  bookmark: MeetingBookmark;
  formattedLine: string;
}

export interface ActionItemInput {
  meetingId: string;
  title: string;
  ownerName: string | null;
  dueDate: string | null;
}

export interface ActionItemPatch {
  title?: string;
  ownerName?: string | null;
  dueDate?: string | null;
  status?: string;
}

export interface MeetingPatch {
  title?: string;
  manualNotes?: string;
  enhancedNotes?: string;
  localOnly?: boolean;
  language?: string;
  summaryLanguage?: string;
  templateId?: string;
  tags?: string[];
  folderId?: string | null;
}

export interface Template {
  id: string;
  name: string;
  description: string;
  systemPrompt: string;
  isBuiltin: boolean;
  createdAt: string;
}

export interface AppSettings {
  sttProvider: string;
  sttBaseUrl: string;
  sttModel: string;
  sttLiveModel: string;
  sttPrompt: string;
  sttHasApiKey: boolean;
  llmProvider: string;
  llmBaseUrl: string;
  llmModel: string;
  llmHasApiKey: boolean;
  strictLocalOnly: boolean;
  theme: "light" | "dark" | "system" | string;
  audioRetention: string;
  obsidianVaultPath: string;
  meetingDetectionEnabled: boolean;
  defaultLanguage: string;
  defaultSummaryLanguage: string;
  onboardingCompleted: boolean;
  micDeviceId: string;
  loopbackDeviceId: string;
  diarizationEnabled: boolean;
  liveSttUseLocal: boolean;
  liveNotesEnabled: boolean;
  liveNotesIntervalSecs: number;
  autoEnhanceAfterTranscription: boolean;
  autoTitleEnabled: boolean;
  backupFolder: string;
  backupInterval: string;
  backupLastAt: string;
  embeddingModel: string;
  embeddingBackend: string;
  calendarHasIcsUrl: boolean;
  calendarGoogleClientId: string;
  calendarMsClientId: string;
  calendarGoogleConnected: boolean;
  calendarMsConnected: boolean;
  calendarGoogleHasSecret: boolean;
  calendarGoogleAccount: string;
  calendarMsAccount: string;
  actionRemindersEnabled: boolean;
  actionReminderLastDate: string;
  globalShortcutRecord: string;
  globalShortcutBookmark: string;
  globalShortcutPause: string;
  miniPillMode: string;
  miniPillX: string;
  miniPillY: string;
}

export interface QuickNoteAddedPayload {
  meetingId: string;
  formattedLine: string;
}

export interface BackupManifest {
  appVersion: string;
  schemaVersion: number;
  createdAt: string;
  meetingCount: number;
  recordingCount: number;
  hasAudio: boolean;
}

export interface RestoreReport {
  manifest: BackupManifest;
  preRestorePath: string;
}

export interface AudioDeviceInfo {
  id: string;
  name: string;
  kind: "mic" | "loopback";
  isDefault: boolean;
}

export interface RecordingStatus {
  isRecording: boolean;
  isPaused: boolean;
  meetingId: string | null;
}

export interface AudioLevelPayload {
  meetingId: string;
  micLevel: number;
  systemLevel: number;
  elapsedSecs: number;
  isPaused: boolean;
}

export interface AudioCaptureWarningPayload {
  meetingId: string;
  kind: "system" | "mic" | string;
  message: string;
}

export interface TranscriptionProgressPayload {
  meetingId: string;
  stage: string;
  message: string;
}

export interface LlmStreamChunkPayload {
  streamId: string;
  meetingId: string;
  delta: string;
  done: boolean;
}

export interface ModelArtifact {
  id: string;
  name: string;
  kind: "whisper" | "diarization" | "runtime" | "embedding" | string;
  description: string;
  sizeMb: number;
  url: string;
  archiveType: string;
  relativePath: string;
  recommended: boolean;
}

export interface ReindexSummary {
  totalMeetings: number;
  indexedMeetings: number;
  skippedMeetings: number;
  backendUsed: string;
  modelTag: string | null;
}

export interface ReindexProgressPayload {
  current: number;
  total: number;
  meetingTitle: string;
  backendUsed: string;
}

export interface OAuthConnectResult {
  provider: string;
  account: string | null;
  syncedEvents: number;
}

export interface ModelStatus {
  artifact: ModelArtifact;
  installed: boolean;
  localPath: string | null;
  runtimeVariant?: string | null;
}

export interface ModelDownloadProgress {
  id: string;
  downloadedBytes: number;
  totalBytes: number | null;
  stage: "downloading" | "extracting" | "completed" | "error" | string;
  error: string | null;
}

export interface HardwareInfo {
  os: string;
  arch: string;
  gpuName: string | null;
  vramMb: number | null;
  recommendedBackend: string;
  recommendedWhisperModel: string;
}

export interface MeetingDetectedPayload {
  appName: string;
  detectedAt: string;
}

export interface LiveSttStatusPayload {
  meetingId: string;
  status: string;
  message: string;
}

export interface LiveNotesStatusPayload {
  meetingId: string;
  status: "updating" | "updated" | "error" | string;
  updatedAt: string | null;
  message: string | null;
}

export interface LiveNotesUpdatedPayload {
  meetingId: string;
  enhancedNotes: string;
  updatedAt: string;
  title?: string | null;
}

export interface AutoEnhanceStatusPayload {
  meetingId: string;
  streamId: string;
  status: "started" | "completed" | "cancelled" | "error" | string;
  message: string | null;
}

export interface MeetingUpdatedPayload {
  meetingId: string;
  reason: "auto-enhance" | "auto-title" | string;
  title?: string | null;
}

export interface ToastItem {
  id: string;
  kind: "error" | "success" | "info";
  message: string;
}

export interface QaErrorState {
  meetingId: string;
  question: string;
  message: string;
}

export type SyncTargetKind = "notion" | "webhook";

export interface NotionTargetConfig {
  targetId: string;
  targetType?: "database" | "page";
  targetTitle?: string;
}

export interface WebhookTargetConfig {
  url: string;
  format: "json" | "slack" | "discord";
  authType: "none" | "bearer" | "header";
  authHeaderName?: string;
}

export interface SyncTarget {
  id: string;
  kind: SyncTargetKind;
  name: string;
  enabled: boolean;
  autoSync: boolean;
  filterTags: string[];
  config: NotionTargetConfig | WebhookTargetConfig | Record<string, unknown>;
  hasSecret: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface SyncTargetInput {
  id?: string;
  kind: SyncTargetKind;
  name: string;
  enabled: boolean;
  autoSync: boolean;
  filterTags: string[];
  config: Record<string, unknown>;
  secret?: string;
  clearSecret?: boolean;
}

export interface MeetingSyncState {
  meetingId: string;
  targetId: string;
  targetName: string;
  targetKind: SyncTargetKind | string;
  status: "synced" | "pending" | "syncing" | "error" | "skipped_local" | string;
  remoteId: string | null;
  remoteUrl: string | null;
  contentHash: string | null;
  lastSyncedAt: string | null;
  lastError: string | null;
  retryCount: number;
  nextRetryAt: string | null;
  updatedAt: string;
}

export interface EmailRecipient {
  name: string;
  email: string | null;
}

export interface EmailDraft {
  subject: string;
  body: string;
  recipients: EmailRecipient[];
  notionUrl: string | null;
  notionTargetId: string | null;
  localOnly: boolean;
}

export interface NotionSearchTarget {
  id: string;
  targetType: "database" | "page" | string;
  title: string;
  url: string;
}

export interface SyncTestResult {
  ok: boolean;
  message: string;
  targetType: string | null;
  targetTitle: string | null;
  remoteUrl: string | null;
}

export interface MeetingSyncUpdatedPayload {
  meetingId: string;
  targetId: string;
  state: MeetingSyncState | null;
}

export interface SyncBatchSummary {
  total: number;
  synced: number;
  alreadyUpToDate: number;
  skipped: number;
  failed: number;
  firstError: string | null;
}
