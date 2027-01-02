import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  ActionItem,
  ActionItemInput,
  ActionItemPatch,
  ActionItemWithMeeting,
  AppSettings,
  ApplyGlossaryResult,
  AudioDeviceInfo,
  BackupManifest,
  CalendarEvent,
  EmailDraft,
  Folder,
  GlossaryTerm,
  GlossaryTermInput,
  HardwareInfo,
  LibraryFilter,
  LibraryQaMessage,
  MeetingBookmark,
  MeetingBrief,
  MeetingDetail,
  MeetingSummary,
  MeetingSyncState,
  ModelStatus,
  NoteRevision,
  NotionSearchTarget,
  OAuthConnectResult,
  QaMessage,
  RecordingStatus,
  ReindexSummary,
  RestoreReport,
  SemanticHit,
  Speaker,
  SyncBatchSummary,
  SyncTarget,
  SyncTargetInput,
  SyncTestResult,
  Template,
  TranscriptExportFormat,
  TranscriptSegment,
  VoiceProfile,
} from "../types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriEnv(): boolean {
  return typeof window !== "undefined" && typeof window.__TAURI_INTERNALS__ !== "undefined";
}

export function toAssetUrl(path: string | null): string | null {
  if (!path) return null;
  if (!isTauriEnv()) return path;
  return convertFileSrc(path);
}

export async function listenEvent<T>(
  event: string,
  handler: (payload: T) => void
): Promise<UnlistenFn> {
  if (!isTauriEnv()) {
    return () => {};
  }
  return listen<T>(event, (e) => handler(e.payload));
}

// --- Browser preview mock state (only used when opened directly in browser outside Tauri) ---
const mockSettings: AppSettings = {
  sttProvider: "local",
  sttBaseUrl: "https://api.openai.com/v1",
  sttModel: "whisper-large-v3-turbo-q5_0",
  sttLiveModel: "whisper-small",
  sttPrompt: "",
  sttHasApiKey: false,
  llmProvider: "local_ollama",
  llmBaseUrl: "http://localhost:11434/v1",
  llmModel: "llama3.2",
  llmHasApiKey: false,
  strictLocalOnly: false,
  theme: "system",
  audioRetention: "keep_forever",
  obsidianVaultPath: "",
  meetingDetectionEnabled: true,
  defaultLanguage: "auto",
  defaultSummaryLanguage: "same",
  onboardingCompleted: true,
  micDeviceId: "",
  loopbackDeviceId: "",
  diarizationEnabled: true,
  liveSttUseLocal: false,
  liveNotesEnabled: true,
  liveNotesIntervalSecs: 60,
  autoEnhanceAfterTranscription: true,
  autoTitleEnabled: true,
  backupFolder: "",
  backupInterval: "manual",
  backupLastAt: "",
  embeddingModel: "",
  embeddingBackend: "auto",
  calendarHasIcsUrl: false,
  calendarGoogleClientId: "",
  calendarMsClientId: "",
  calendarGoogleConnected: false,
  calendarMsConnected: false,
  calendarGoogleHasSecret: false,
  calendarGoogleAccount: "",
  calendarMsAccount: "",
  actionRemindersEnabled: true,
  actionReminderLastDate: "",
  globalShortcutRecord: "CommandOrControl+Shift+R",
  globalShortcutBookmark: "CommandOrControl+Shift+B",
  globalShortcutPause: "",
  miniPillMode: "auto_unfocused",
  miniPillX: "",
  miniPillY: "",
};

let mockVoiceProfiles: VoiceProfile[] = [
  {
    id: "vp-1",
    displayName: "Elena",
    sampleCount: 3,
    updatedAt: new Date().toISOString(),
  },
  {
    id: "vp-2",
    displayName: "Marcus",
    sampleCount: 1,
    updatedAt: new Date().toISOString(),
  },
];

let mockFolders: Folder[] = [];
let mockGlossaryTerms: GlossaryTerm[] = [];

const mockMeeting: MeetingDetail = {
  id: "preview-1",
  title: "Q4 Architecture & Local AI Sync",
  createdAt: new Date().toISOString(),
  updatedAt: new Date().toISOString(),
  durationSecs: 1420,
  status: "ready",
  audioPath: null,
  localOnly: true,
  language: "auto",
  summaryLanguage: "same",
  templateId: "tpl-general",
  manualNotes:
    "- Check RTX 4050 VRAM budget for turbo model\n- Need speaker renaming right in transcript\n- Strict local-only toggle per meeting",
  enhancedNotes:
    "## Overview\nThe team aligned on shipping Folio with bundled local transcription (`whisper.cpp`) and ONNX multi-speaker diarization (`sherpa-onnx`) on day one [00:12], keeping OpenAI-compatible APIs optional.\n\n## Key Decisions\n- **Audio Capture:** Record 16 kHz stereo WAV with Left = Mic (`You`) and Right = System Loopback (`Remote`) [00:19].\n- **Privacy:** Enforce Strict Local-Only Mode in Rust so external endpoints are hard-blocked [00:26].\n\n## Action Items\n- **Alex:** Verify WASAPI loopback silence padding.\n- **Elena:** Finalize template prompts for 1:1s and Design Reviews.",
  sourceType: "live",
  tags: ["engineering"],
  folderId: null,
  isPinned: false,
  speakers: [
    { id: "sp1", meetingId: "preview-1", speakerKey: "you", displayName: "You", color: "#1F5E4B" },
    { id: "sp2", meetingId: "preview-1", speakerKey: "remote_0", displayName: "Elena", color: "#3B6E8C" },
    { id: "sp3", meetingId: "preview-1", speakerKey: "remote_1", displayName: "Marcus", color: "#8C5E3B" },
  ],
  segments: [
    {
      id: "seg1",
      meetingId: "preview-1",
      channel: "system",
      speakerKey: "remote_0",
      startMs: 12000,
      endMs: 18500,
      text: "Let's walk through the dual-stream WASAPI capture and how speaker labels map onto remote audio.",
      isFinal: true,
      pass: "final",
    },
    {
      id: "seg2",
      meetingId: "preview-1",
      channel: "mic",
      speakerKey: "you",
      startMs: 19000,
      endMs: 25400,
      text: "Mic goes directly to the You channel, and system loopback runs through local sherpa-onnx diarization.",
      isFinal: true,
      pass: "final",
    },
    {
      id: "seg3",
      meetingId: "preview-1",
      channel: "system",
      speakerKey: "remote_1",
      startMs: 26200,
      endMs: 32000,
      text: "Great—and in Strict Local-Only Mode we should block any non-localhost URL before sending audio or text.",
      isFinal: true,
      pass: "final",
    },
  ],
  qaMessages: [],
  actionItems: [],
  calendarEventId: null,
  bookmarks: [],
};

function isoDateDaysFromNow(days: number): string {
  const d = new Date();
  d.setDate(d.getDate() + days);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

let mockActionItems: ActionItem[] = [
  {
    id: "mock-action-1",
    meetingId: "preview-1",
    title: "Send pricing page to Elena",
    ownerSpeakerKey: "remote_0",
    ownerName: "Elena",
    dueDate: isoDateDaysFromNow(-1),
    status: "open",
    evidenceStartMs: 252_000,
    source: "llm",
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
  },
  {
    id: "mock-action-2",
    meetingId: "preview-1",
    title: "Book the venue",
    ownerSpeakerKey: null,
    ownerName: null,
    dueDate: isoDateDaysFromNow(3),
    status: "open",
    evidenceStartMs: null,
    source: "llm",
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
  },
  {
    id: "mock-action-3",
    meetingId: "preview-1",
    title: "Share the agenda",
    ownerSpeakerKey: null,
    ownerName: null,
    dueDate: null,
    status: "done",
    evidenceStartMs: null,
    source: "user",
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
  },
];

let mockCalendarEvents: CalendarEvent[] = [
  {
    id: "mock-cal-1",
    title: "Design Review with Elena",
    startAt: new Date(Date.now() + 2 * 60 * 60 * 1000).toISOString(),
    endAt: new Date(Date.now() + 3 * 60 * 60 * 1000).toISOString(),
    attendees: ["Elena Park", "Sam Ortiz"],
    location: "Room A",
    url: null,
    source: "ics_file",
    externalId: "mock-cal-1#2026",
    createdAt: new Date().toISOString(),
  },
  {
    id: "mock-cal-2",
    title: "Sprint Planning",
    startAt: new Date(Date.now() + 26 * 60 * 60 * 1000).toISOString(),
    endAt: new Date(Date.now() + 27 * 60 * 60 * 1000).toISOString(),
    attendees: ["You", "Priya Nair"],
    location: null,
    url: "https://example.com/meet",
    source: "ics_url",
    externalId: "mock-cal-2#2026",
    createdAt: new Date().toISOString(),
  },
];

function sortActionItems(items: ActionItem[]): ActionItem[] {
  return [...items].sort((a, b) => {
    const doneDiff = Number(a.status === "done") - Number(b.status === "done");
    if (doneDiff !== 0) return doneDiff;
    if (a.dueDate === null && b.dueDate !== null) return 1;
    if (a.dueDate !== null && b.dueDate === null) return -1;
    if (a.dueDate && b.dueDate && a.dueDate !== b.dueDate) {
      return a.dueDate < b.dueDate ? -1 : 1;
    }
    return a.createdAt < b.createdAt ? -1 : a.createdAt > b.createdAt ? 1 : 0;
  });
}

export const api = {
  getSettings: (): Promise<AppSettings> =>
    isTauriEnv() ? invoke("get_settings") : Promise.resolve({ ...mockSettings }),

  updateSettings: (patch: Record<string, string>): Promise<AppSettings> =>
    isTauriEnv()
      ? invoke("update_settings", { patch })
      : Promise.resolve({ ...mockSettings }),

  listMeetings: (query?: string): Promise<MeetingSummary[]> =>
    isTauriEnv()
      ? invoke("list_meetings", { query: query || null })
      : Promise.resolve([
          {
            id: mockMeeting.id,
            title: mockMeeting.title,
            createdAt: mockMeeting.createdAt,
            updatedAt: mockMeeting.updatedAt,
            durationSecs: mockMeeting.durationSecs,
            status: mockMeeting.status,
            localOnly: mockMeeting.localOnly,
            sourceType: mockMeeting.sourceType,
            preview: "The team aligned on shipping Folio with bundled local transcription...",
            speakerCount: 3,
            tags: mockMeeting.tags,
            folderId: mockMeeting.folderId,
            isPinned: mockMeeting.isPinned,
          },
        ]),

  getMeeting: (id: string): Promise<MeetingDetail> =>
    isTauriEnv() ? invoke("get_meeting", { id }) : Promise.resolve(mockMeeting),

  createMeeting: (params?: {
    title?: string;
    localOnly?: boolean;
    language?: string;
    summaryLanguage?: string;
    templateId?: string;
    folderId?: string;
  }): Promise<MeetingDetail> =>
    isTauriEnv()
      ? invoke("create_meeting", params ?? {})
      : Promise.resolve({
          ...mockMeeting,
          id: `preview-${Date.now()}`,
          title: params?.title || "New Meeting",
          folderId: params?.folderId ?? null,
          isPinned: false,
        }),

  updateMeeting: (params: {
    id: string;
    title?: string;
    manualNotes?: string;
    enhancedNotes?: string;
    localOnly?: boolean;
    language?: string;
    summaryLanguage?: string;
    templateId?: string;
    tags?: string[];
    folderId?: string | null;
  }): Promise<MeetingDetail> =>
    isTauriEnv()
      ? invoke("update_meeting", {
          ...params,
          folderId:
            params.folderId === undefined ? undefined : params.folderId === null ? "" : params.folderId,
        })
      : Promise.resolve({
          ...mockMeeting,
          ...params,
          folderId: params.folderId === undefined ? mockMeeting.folderId : params.folderId,
        }),

  setMeetingPinned: (id: string, pinned: boolean): Promise<MeetingDetail> =>
    isTauriEnv()
      ? invoke("set_meeting_pinned", { id, pinned })
      : Promise.resolve().then(() => {
          mockMeeting.isPinned = pinned;
          return { ...mockMeeting, id, isPinned: pinned };
        }),

  bulkMoveMeetingsToFolder: (ids: string[], folderId: string | null): Promise<number> =>
    isTauriEnv()
      ? invoke("bulk_move_meetings_to_folder", { ids, folderId })
      : Promise.resolve().then(() => {
          if (ids.includes(mockMeeting.id)) {
            mockMeeting.folderId = folderId;
          }
          return ids.length;
        }),

  bulkAddTagToMeetings: (ids: string[], tag: string): Promise<number> =>
    isTauriEnv()
      ? invoke("bulk_add_tag_to_meetings", { ids, tag })
      : Promise.resolve().then(() => {
          const clean = tag.trim().toLowerCase();
          if (clean && ids.includes(mockMeeting.id) && !mockMeeting.tags.includes(clean)) {
            mockMeeting.tags = [...mockMeeting.tags, clean];
          }
          return clean ? ids.length : 0;
        }),

  bulkDeleteMeetings: (ids: string[]): Promise<number> =>
    isTauriEnv() ? invoke("bulk_delete_meetings", { ids }) : Promise.resolve(ids.length),

  listFolders: (): Promise<Folder[]> =>
    isTauriEnv() ? invoke("list_folders") : Promise.resolve([...mockFolders]),

  upsertFolder: (params: {
    id?: string | null;
    name: string;
    color?: string | null;
    defaultTemplateId?: string | null;
  }): Promise<Folder> =>
    isTauriEnv()
      ? invoke("upsert_folder", {
          id: params.id ?? null,
          name: params.name,
          color: params.color ?? null,
          defaultTemplateId: params.defaultTemplateId ?? null,
        })
      : Promise.resolve().then(() => {
          const now = new Date().toISOString();
          if (params.id) {
            const idx = mockFolders.findIndex((f) => f.id === params.id);
            if (idx >= 0) {
              mockFolders[idx] = {
                ...mockFolders[idx],
                name: params.name.trim(),
                color: params.color || mockFolders[idx].color,
                defaultTemplateId:
                  params.defaultTemplateId === undefined
                    ? mockFolders[idx].defaultTemplateId
                    : params.defaultTemplateId || null,
                updatedAt: now,
              };
              return mockFolders[idx];
            }
          }
          const created: Folder = {
            id: `folder-${Date.now()}`,
            name: params.name.trim(),
            color: params.color || "#1F5E4B",
            defaultTemplateId: params.defaultTemplateId ?? null,
            meetingCount: 0,
            createdAt: now,
            updatedAt: now,
          };
          mockFolders = [...mockFolders, created];
          return created;
        }),

  listNoteRevisions: (meetingId: string): Promise<NoteRevision[]> =>
    isTauriEnv() ? invoke("list_note_revisions", { meetingId }) : Promise.resolve([]),

  restoreNoteRevision: (meetingId: string, revisionId: string): Promise<MeetingDetail> =>
    isTauriEnv()
      ? invoke("restore_note_revision", { meetingId, revisionId })
      : Promise.resolve(mockMeeting),

  deleteFolder: (id: string): Promise<boolean> =>
    isTauriEnv()
      ? invoke("delete_folder", { id })
      : Promise.resolve().then(() => {
          const before = mockFolders.length;
          mockFolders = mockFolders.filter((f) => f.id !== id);
          return mockFolders.length < before;
        }),

  listGlossaryTerms: (): Promise<GlossaryTerm[]> =>
    isTauriEnv() ? invoke("list_glossary_terms") : Promise.resolve([...mockGlossaryTerms]),

  upsertGlossaryTerm: (input: GlossaryTermInput): Promise<GlossaryTerm> =>
    isTauriEnv()
      ? invoke("upsert_glossary_term", { input })
      : Promise.resolve().then(() => {
          const created: GlossaryTerm = {
            id: input.id || `gloss-${Date.now()}`,
            wrongPattern: input.wrongPattern.trim(),
            replacement: input.replacement.trim(),
            caseSensitive: Boolean(input.caseSensitive),
            createdAt: new Date().toISOString(),
          };
          mockGlossaryTerms = [
            ...mockGlossaryTerms.filter((t) => t.id !== created.id),
            created,
          ];
          return created;
        }),

  deleteGlossaryTerm: (id: string): Promise<boolean> =>
    isTauriEnv()
      ? invoke("delete_glossary_term", { id })
      : Promise.resolve().then(() => {
          const before = mockGlossaryTerms.length;
          mockGlossaryTerms = mockGlossaryTerms.filter((t) => t.id !== id);
          return mockGlossaryTerms.length < before;
        }),

  applyGlossaryToMeeting: (meetingId: string): Promise<ApplyGlossaryResult> =>
    isTauriEnv()
      ? invoke("apply_glossary_to_meeting", { meetingId })
      : Promise.resolve({ meeting: mockMeeting, updatedCount: 0 }),

  deleteMeeting: (id: string): Promise<void> =>
    isTauriEnv() ? invoke("delete_meeting", { id }) : Promise.resolve(),

  renameSpeaker: (
    meetingId: string,
    speakerKey: string,
    newName: string,
    rememberVoice?: boolean
  ): Promise<Speaker[]> =>
    isTauriEnv()
      ? invoke("rename_speaker", {
          meetingId,
          speakerKey,
          newName,
          rememberVoice: rememberVoice ?? null,
        })
      : Promise.resolve(
          mockMeeting.speakers.map((s) =>
            s.speakerKey === speakerKey
              ? { ...s, displayName: newName, suggestedSpeakerName: null, suggestedConfidence: null }
              : s
          )
        ),

  listVoiceProfiles: (): Promise<VoiceProfile[]> =>
    isTauriEnv() ? invoke("list_voice_profiles") : Promise.resolve([...mockVoiceProfiles]),

  deleteVoiceProfile: (id: string): Promise<boolean> =>
    isTauriEnv()
      ? invoke("delete_voice_profile", { id })
      : Promise.resolve().then(() => {
          const before = mockVoiceProfiles.length;
          mockVoiceProfiles = mockVoiceProfiles.filter((p) => p.id !== id);
          return mockVoiceProfiles.length < before;
        }),

  deleteAllVoiceProfiles: (): Promise<number> =>
    isTauriEnv()
      ? invoke("delete_all_voice_profiles")
      : Promise.resolve().then(() => {
          const count = mockVoiceProfiles.length;
          mockVoiceProfiles = [];
          return count;
        }),

  getVoiceprintStatus: (): Promise<boolean> =>
    isTauriEnv() ? invoke("get_voiceprint_status") : Promise.resolve(true),

  dismissSpeakerSuggestion: (meetingId: string, speakerKey: string): Promise<Speaker[]> =>
    isTauriEnv()
      ? invoke("dismiss_speaker_suggestion", { meetingId, speakerKey })
      : Promise.resolve(
          mockMeeting.speakers.map((s) =>
            s.speakerKey === speakerKey
              ? { ...s, suggestedSpeakerName: null, suggestedConfidence: null }
              : s
          )
        ),

  listAllTags: (): Promise<string[]> =>
    isTauriEnv() ? invoke("list_all_tags") : Promise.resolve([...mockMeeting.tags]),

  addSpeaker: (meetingId: string, displayName: string): Promise<Speaker> =>
    isTauriEnv()
      ? invoke("add_speaker", { meetingId, displayName })
      : Promise.resolve({
          id: `sp-${Date.now()}`,
          meetingId,
          speakerKey: `custom_${Date.now()}`,
          displayName,
          color: "#4E7A51",
        }),

  mergeSpeakers: (
    meetingId: string,
    fromSpeakerKey: string,
    intoSpeakerKey: string
  ): Promise<MeetingDetail> =>
    isTauriEnv()
      ? invoke("merge_speakers", { meetingId, fromSpeakerKey, intoSpeakerKey })
      : Promise.resolve(mockMeeting),

  updateTranscriptSegment: (params: {
    meetingId: string;
    segmentId: string;
    text?: string;
    speakerKey?: string;
  }): Promise<TranscriptSegment> =>
    invoke("update_transcript_segment", {
      meetingId: params.meetingId,
      segmentId: params.segmentId,
      text: params.text ?? null,
      speakerKey: params.speakerKey ?? null,
    }),

  listTemplates: (): Promise<Template[]> =>
    isTauriEnv()
      ? invoke("list_templates")
      : Promise.resolve([
          {
            id: "tpl-general",
            name: "General Meeting",
            description: "Balanced summary, decisions, and action items.",
            systemPrompt: "",
            isBuiltin: true,
            createdAt: new Date().toISOString(),
          },
        ]),

  upsertTemplate: (params: {
    id?: string;
    name: string;
    description: string;
    systemPrompt: string;
  }): Promise<Template> =>
    isTauriEnv()
      ? invoke("upsert_template", params)
      : Promise.resolve({
          id: params.id ?? `tpl-${Date.now()}`,
          name: params.name,
          description: params.description,
          systemPrompt: params.systemPrompt,
          isBuiltin: false,
          createdAt: new Date().toISOString(),
        }),

  deleteTemplate: (id: string): Promise<void> => invoke("delete_template", { id }),

  getAudioDevices: (): Promise<AudioDeviceInfo[]> =>
    isTauriEnv() ? invoke("get_audio_devices") : Promise.resolve([]),

  getRecordingStatus: (): Promise<RecordingStatus> =>
    isTauriEnv()
      ? invoke("get_recording_status")
      : Promise.resolve({ isRecording: false, isPaused: false, meetingId: null }),

  pauseRecording: (): Promise<RecordingStatus> =>
    isTauriEnv()
      ? invoke("pause_recording")
      : Promise.resolve({ isRecording: true, isPaused: true, meetingId: null }),

  resumeRecording: (): Promise<RecordingStatus> =>
    isTauriEnv()
      ? invoke("resume_recording")
      : Promise.resolve({ isRecording: true, isPaused: false, meetingId: null }),

  getAudioUrl: (meetingId: string): Promise<string | null> =>
    isTauriEnv() ? invoke("get_audio_url", { meetingId }) : Promise.resolve(null),

  startRecording: (meetingId?: string): Promise<MeetingDetail> =>
    invoke("start_recording", { meetingId: meetingId ?? null }),

  stopRecording: (runFinalPass = true): Promise<MeetingDetail> =>
    invoke("stop_recording", { runFinalPass }),

  importAudioFile: (filePath: string, title?: string, jobId?: string): Promise<MeetingDetail> =>
    invoke("import_audio_file", {
      filePath,
      title: title ?? null,
      jobId: jobId ?? null,
    }),

  cancelAudioImport: (jobId: string): Promise<boolean> =>
    isTauriEnv() ? invoke("cancel_audio_import", { jobId }) : Promise.resolve(false),

  addMeetingBookmark: (params?: {
    meetingId?: string;
    timestampMs?: number;
    label?: string;
  }): Promise<MeetingBookmark> =>
    isTauriEnv()
      ? invoke("add_meeting_bookmark", {
          meetingId: params?.meetingId ?? null,
          timestampMs: params?.timestampMs ?? null,
          label: params?.label ?? null,
        })
      : Promise.resolve({
          id: `bm-${Date.now()}`,
          meetingId: params?.meetingId ?? mockMeeting.id,
          timestampMs: params?.timestampMs ?? 0,
          label: params?.label ?? "",
          createdAt: new Date().toISOString(),
        }),

  updateMeetingBookmark: (id: string, label: string): Promise<MeetingBookmark> =>
    isTauriEnv()
      ? invoke("update_meeting_bookmark", { id, label })
      : Promise.resolve({
          id,
          meetingId: mockMeeting.id,
          timestampMs: 0,
          label,
          createdAt: new Date().toISOString(),
        }),

  deleteMeetingBookmark: (id: string): Promise<boolean> =>
    isTauriEnv() ? invoke("delete_meeting_bookmark", { id }) : Promise.resolve(true),

  retranscribeMeeting: (meetingId: string): Promise<void> =>
    invoke("retranscribe_meeting", { meetingId }),

  discoverLlmModels: (baseUrl: string, apiKeyOverride?: string): Promise<string[]> =>
    invoke("discover_llm_models", {
      baseUrl,
      apiKeyOverride: apiKeyOverride ?? null,
    }),

  enhanceMeetingNotes: (
    meetingId: string,
    templateId: string,
    streamId: string
  ): Promise<MeetingDetail> =>
    invoke("enhance_meeting_notes", { meetingId, templateId, streamId }),

  askMeetingAi: (
    meetingId: string,
    question: string,
    streamId: string
  ): Promise<QaMessage> =>
    invoke("ask_meeting_ai", { meetingId, question, streamId }),

  askLibraryAi: (
    question: string,
    streamId: string,
    filter?: LibraryFilter
  ): Promise<LibraryQaMessage> =>
    invoke("ask_library_ai", {
      question,
      streamId,
      filter: filter ?? null,
    }),

  listLibraryQa: (): Promise<LibraryQaMessage[]> => invoke("list_library_qa"),

  clearLibraryQa: (): Promise<void> => invoke("clear_library_qa"),

  searchMeetingsSemantic: (
    query: string,
    filter?: LibraryFilter
  ): Promise<SemanticHit[]> =>
    invoke("search_meetings_semantic", { query, filter: filter ?? null }),

  cancelLlmStream: (streamId: string): Promise<boolean> =>
    isTauriEnv() ? invoke("cancel_llm_stream", { streamId }) : Promise.resolve(false),

  takeRecoveredMeetings: (): Promise<string[]> =>
    isTauriEnv() ? invoke("take_recovered_meetings") : Promise.resolve([]),

  clearMeetingQa: (meetingId: string): Promise<void> =>
    invoke("clear_meeting_qa", { meetingId }),

  exportMeetingMarkdown: (meetingId: string, saveToFile = false): Promise<string | null> =>
    isTauriEnv()
      ? invoke("export_meeting_markdown", {
          meetingId,
          saveToFile,
        })
      : Promise.resolve(`# ${mockMeeting.title}\n`),

  exportMeetingTranscript: (
    meetingId: string,
    format: TranscriptExportFormat,
    saveToFile = false
  ): Promise<string | null> =>
    isTauriEnv()
      ? invoke("export_meeting_transcript", {
          meetingId,
          format,
          saveToFile,
        })
      : Promise.resolve(
          mockMeeting.segments.map((s) => `${s.speakerKey}: ${s.text}`).join("\n")
        ),

  exportMeetingHtml: (
    meetingId: string,
    options?: { includeTranscript?: boolean; saveToFile?: boolean }
  ): Promise<string | null> =>
    isTauriEnv()
      ? invoke("export_meeting_html", {
          meetingId,
          includeTranscript: options?.includeTranscript ?? true,
          saveToFile: options?.saveToFile ?? false,
        })
      : Promise.resolve(
          `<!doctype html><html><head><meta charset="utf-8"><title>${mockMeeting.title}</title></head><body><h1>${mockMeeting.title}</h1></body></html>`
        ),

  exportMeetingAudio: (meetingId: string): Promise<boolean> =>
    isTauriEnv() ? invoke("export_meeting_audio", { meetingId }) : Promise.resolve(false),

  exportMeetingsBundle: (
    meetingIds: string[],
    format: "markdown" | "html",
    includeTranscript = true
  ): Promise<number | null> =>
    isTauriEnv()
      ? invoke("export_meetings_bundle", { meetingIds, format, includeTranscript })
      : Promise.resolve(meetingIds.length),

  showMainWindow: (): Promise<void> =>
    isTauriEnv() ? invoke("show_main_window") : Promise.resolve(),

  toggleCallPill: (visible?: boolean): Promise<boolean> =>
    isTauriEnv()
      ? invoke("toggle_call_pill", { visible: visible ?? null })
      : Promise.resolve(Boolean(visible)),

  setCallPillExpanded: (expanded: boolean): Promise<void> =>
    isTauriEnv() ? invoke("set_call_pill_expanded", { expanded }) : Promise.resolve(),

  appendRecordingQuickNote: (note: string): Promise<string> =>
    isTauriEnv()
      ? invoke("append_recording_quick_note", { note })
      : Promise.resolve(note.startsWith("- ") ? note : `- ${note}`),

  pickBackupFolder: (): Promise<string | null> =>
    isTauriEnv() ? invoke("pick_backup_folder") : Promise.resolve(null),

  createBackup: (params: { passphrase: string | null }): Promise<BackupManifest> =>
    isTauriEnv()
      ? invoke("create_backup", { passphrase: params.passphrase })
      : Promise.resolve({
          appVersion: "0.1.0",
          schemaVersion: 10,
          createdAt: new Date().toISOString(),
          meetingCount: 0,
          recordingCount: 0,
          hasAudio: false,
        }),

  inspectBackup: (params: {
    path: string;
    passphrase: string | null;
  }): Promise<BackupManifest> =>
    isTauriEnv()
      ? invoke("inspect_backup", { path: params.path, passphrase: params.passphrase })
      : Promise.resolve({
          appVersion: "0.1.0",
          schemaVersion: 1,
          createdAt: new Date().toISOString(),
          meetingCount: 0,
          recordingCount: 0,
          hasAudio: false,
        }),

  restoreBackup: (params: {
    path: string;
    passphrase: string | null;
  }): Promise<RestoreReport> =>
    isTauriEnv()
      ? invoke("restore_backup", { path: params.path, passphrase: params.passphrase })
      : Promise.resolve({
          manifest: {
            appVersion: "0.1.0",
            schemaVersion: 1,
            createdAt: new Date().toISOString(),
            meetingCount: 0,
            recordingCount: 0,
            hasAudio: false,
          },
          preRestorePath: "",
        }),

  listActionItems: (params: {
    meetingId?: string | null;
    status?: string | null;
  }): Promise<ActionItem[]> =>
    isTauriEnv()
      ? invoke("list_action_items", {
          meetingId: params.meetingId ?? null,
          status: params.status ?? null,
        })
      : Promise.resolve(
          sortActionItems(
            mockActionItems.filter(
              (item) =>
                (!params.meetingId || item.meetingId === params.meetingId) &&
                (!params.status || item.status === params.status),
            ),
          ),
        ),

  listActionItemsInbox: (status?: string): Promise<ActionItemWithMeeting[]> =>
    isTauriEnv()
      ? invoke("list_action_items_inbox", { status: status ?? null })
      : Promise.resolve(
          sortActionItems(
            mockActionItems.filter((i) => !status || i.status === status),
          ).map((item) => ({
            ...item,
            meetingTitle: mockMeeting.title,
            meetingCreatedAt: mockMeeting.createdAt,
          })),
        ),

  addActionItem: (input: ActionItemInput): Promise<ActionItem> =>
    isTauriEnv()
      ? invoke("add_action_item", { input })
      : Promise.resolve().then(() => {
          const item: ActionItem = {
            id: `mock-action-${mockActionItems.length + 1}-${Date.now()}`,
            meetingId: input.meetingId,
            title: input.title,
            ownerSpeakerKey: null,
            ownerName: input.ownerName,
            dueDate: input.dueDate,
            status: "open",
            evidenceStartMs: null,
            source: "user",
            createdAt: new Date().toISOString(),
            updatedAt: new Date().toISOString(),
          };
          mockActionItems.push(item);
          return item;
        }),

  updateActionItem: (id: string, patch: ActionItemPatch): Promise<ActionItem> =>
    isTauriEnv()
      ? invoke("update_action_item", { id, patch })
      : Promise.resolve().then(() => {
          const item = mockActionItems.find((i) => i.id === id);
          if (!item) throw new Error(`Action item ${id} not found`);
          if (patch.title !== undefined) item.title = patch.title;
          if (patch.ownerName !== undefined) item.ownerName = patch.ownerName;
          if (patch.dueDate !== undefined) item.dueDate = patch.dueDate;
          if (patch.status !== undefined) item.status = patch.status;
          item.updatedAt = new Date().toISOString();
          return { ...item };
        }),

  deleteActionItem: (id: string): Promise<boolean> =>
    isTauriEnv()
      ? invoke("delete_action_item", { id })
      : Promise.resolve().then(() => {
          const before = mockActionItems.length;
          mockActionItems = mockActionItems.filter((i) => i.id !== id);
          return mockActionItems.length < before;
        }),

  countOpenOverdueActionItems: (): Promise<number> =>
    isTauriEnv()
      ? invoke("count_open_overdue_action_items")
      : Promise.resolve(
          mockActionItems.filter(
            (i) => i.status === "open" && i.dueDate !== null && i.dueDate < isoDateDaysFromNow(0),
          ).length,
        ),

  importCalendarFile: (path: string): Promise<number> =>
    isTauriEnv()
      ? invoke("import_calendar_file", { path })
      : Promise.resolve(mockCalendarEvents.length),

  setCalendarIcsUrl: (url: string | null): Promise<boolean> =>
    isTauriEnv()
      ? invoke("set_calendar_ics_url", { url })
      : Promise.resolve(Boolean(url?.trim())),

  listCalendarEvents: (): Promise<CalendarEvent[]> =>
    isTauriEnv()
      ? invoke("list_calendar_events")
      : Promise.resolve([...mockCalendarEvents].sort((a, b) => (a.startAt < b.startAt ? -1 : 1))),

  deleteCalendarEvent: (id: string): Promise<boolean> =>
    isTauriEnv()
      ? invoke("delete_calendar_event", { id })
      : Promise.resolve().then(() => {
          const before = mockCalendarEvents.length;
          mockCalendarEvents = mockCalendarEvents.filter((e) => e.id !== id);
          return mockCalendarEvents.length < before;
        }),

  refreshCalendarIcsUrl: (): Promise<number> =>
    isTauriEnv()
      ? invoke("refresh_calendar_ics_url")
      : Promise.resolve(mockCalendarEvents.length),

  connectCalendarOauth: (
    provider: "google" | "microsoft",
    clientId?: string,
    clientSecret?: string
  ): Promise<OAuthConnectResult> =>
    isTauriEnv()
      ? invoke("connect_calendar_oauth", {
          provider,
          clientId: clientId?.trim() || null,
          clientSecret: clientSecret?.trim() || null,
        })
      : Promise.resolve({
          provider,
          account: provider === "google" ? "you@gmail.com" : "you@outlook.com",
          syncedEvents: 2,
        }),

  syncCalendarOauth: (provider: "google" | "microsoft"): Promise<number> =>
    isTauriEnv()
      ? invoke("sync_calendar_oauth", { provider })
      : Promise.resolve(mockCalendarEvents.length),

  disconnectCalendarOauth: (
    provider: "google" | "microsoft",
    clearEvents = false
  ): Promise<number> =>
    isTauriEnv()
      ? invoke("disconnect_calendar_oauth", { provider, clearEvents })
      : Promise.resolve().then(() => {
          if (clearEvents) {
            const before = mockCalendarEvents.length;
            mockCalendarEvents = mockCalendarEvents.filter((e) => e.source !== provider);
            return before - mockCalendarEvents.length;
          }
          return 0;
        }),

  reindexAllMeetings: (): Promise<ReindexSummary> =>
    isTauriEnv()
      ? invoke("reindex_all_meetings")
      : Promise.resolve({
          totalMeetings: 1,
          indexedMeetings: 1,
          skippedMeetings: 0,
          backendUsed: "local",
          modelTag: "local:embed-multilingual-e5-small",
        }),

  getMeetingBrief: (eventId: string): Promise<MeetingBrief | null> =>
    isTauriEnv()
      ? invoke("get_meeting_brief", { eventId })
      : Promise.resolve({
          meeting: {
            id: mockMeeting.id,
            title: mockMeeting.title,
            createdAt: mockMeeting.createdAt,
            updatedAt: mockMeeting.updatedAt,
            durationSecs: mockMeeting.durationSecs,
            status: mockMeeting.status,
            localOnly: mockMeeting.localOnly,
            sourceType: mockMeeting.sourceType,
            preview: "",
            speakerCount: 2,
            tags: [],
            folderId: null,
            isPinned: mockMeeting.isPinned,
          },
          openActionItems: mockActionItems.filter((i) => i.status === "open"),
        }),

  createMeetingFromCalendarEvent: (
    eventId: string,
    folderId?: string | null
  ): Promise<MeetingDetail> =>
    isTauriEnv()
      ? invoke("create_meeting_from_calendar_event", {
          eventId,
          folderId: folderId ?? null,
        })
      : Promise.resolve().then(() => {
          const event = mockCalendarEvents.find((e) => e.id === eventId);
          return {
            ...mockMeeting,
            id: `prep-${eventId}`,
            title: event?.title ?? "Upcoming Meeting",
            calendarEventId: eventId,
            folderId: folderId ?? mockMeeting.folderId,
            manualNotes: event
              ? `**Scheduled:** ${event.startAt}\n**Attendees:** ${event.attendees.join(", ")}\n\n### Agenda & Notes\n- `
              : "### Agenda & Notes\n- ",
          };
        }),

  getHardwareInfo: (): Promise<HardwareInfo> =>
    isTauriEnv()
      ? invoke("get_hardware_info")
      : Promise.resolve({
          os: "windows",
          arch: "x86_64",
          gpuName: "NVIDIA GeForce RTX 4050 Laptop GPU",
          vramMb: 6141,
          recommendedBackend: "NVIDIA CUDA / Vulkan GPU acceleration",
          recommendedWhisperModel: "whisper-large-v3-turbo-q5_0",
        }),

  listModels: (): Promise<ModelStatus[]> =>
    isTauriEnv() ? invoke("list_models") : Promise.resolve([]),

  downloadModel: (artifactId: string): Promise<ModelStatus> =>
    invoke("download_model", { artifactId }),

  deleteModel: (artifactId: string): Promise<void> =>
    invoke("delete_model", { artifactId }),

  listSyncTargets: (): Promise<SyncTarget[]> =>
    isTauriEnv() ? invoke("list_sync_targets") : Promise.resolve([]),

  upsertSyncTarget: (input: SyncTargetInput): Promise<SyncTarget> =>
    isTauriEnv()
      ? invoke("upsert_sync_target", { input })
      : Promise.resolve({
          id: input.id || `sync-${Date.now()}`,
          kind: input.kind,
          name: input.name,
          enabled: input.enabled,
          autoSync: input.autoSync,
          filterTags: input.filterTags,
          config: input.config,
          hasSecret: Boolean(input.secret),
          createdAt: new Date().toISOString(),
          updatedAt: new Date().toISOString(),
        }),

  deleteSyncTarget: (id: string): Promise<void> =>
    isTauriEnv() ? invoke("delete_sync_target", { id }) : Promise.resolve(),

  testSyncTarget: (params: {
    kind: string;
    targetId?: string;
    config: Record<string, unknown>;
    secretOverride?: string;
  }): Promise<SyncTestResult> =>
    isTauriEnv()
      ? invoke("test_sync_target", {
          kind: params.kind,
          targetId: params.targetId ?? null,
          config: params.config,
          secretOverride: params.secretOverride ?? null,
        })
      : Promise.resolve({
          ok: true,
          message: "Preview mode test OK.",
          targetType: params.kind,
          targetTitle: "Preview Target",
          remoteUrl: null,
        }),

  searchNotionTargets: (params: {
    targetId?: string;
    tokenOverride?: string;
    query?: string;
  }): Promise<NotionSearchTarget[]> =>
    isTauriEnv()
      ? invoke("search_notion_targets", {
          targetId: params.targetId ?? null,
          tokenOverride: params.tokenOverride ?? null,
          query: params.query ?? null,
        })
      : Promise.resolve([]),

  listMeetingSyncStates: (meetingId: string): Promise<MeetingSyncState[]> =>
    isTauriEnv() ? invoke("list_meeting_sync_states", { meetingId }) : Promise.resolve([]),

  syncMeetingNow: (meetingId: string, targetId?: string): Promise<MeetingSyncState[]> =>
    isTauriEnv()
      ? invoke("sync_meeting_now", { meetingId, targetId: targetId ?? null })
      : Promise.resolve([]),

  syncTargetAllMeetings: (targetId: string, force = false): Promise<SyncBatchSummary> =>
    isTauriEnv()
      ? invoke("sync_target_all_meetings", { targetId, force })
      : Promise.resolve({
          total: 0,
          synced: 0,
          alreadyUpToDate: 0,
          skipped: 0,
          failed: 0,
          firstError: null,
        }),

  openExternalUrl: (url: string): Promise<void> =>
    isTauriEnv()
      ? invoke("open_external_url", { url })
      : Promise.resolve(void window.open(url, "_blank", "noopener,noreferrer")),

  getEmailDraft: (meetingId: string): Promise<EmailDraft> =>
    isTauriEnv()
      ? invoke("get_email_draft", { meetingId })
      : Promise.reject(new Error("Email summaries are available in the desktop app.")),

  openMailDraft: (recipients: string[], subject: string, body: string): Promise<void> =>
    isTauriEnv()
      ? invoke("open_mail_draft", { recipients, subject, body })
      : Promise.reject(new Error("Email summaries are available in the desktop app.")),
};
