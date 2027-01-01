import { useEffect } from "react";
import type {
  AppSettings,
  Folder,
  MeetingDetail,
  MeetingSummary,
  SyncTarget,
  Template,
  ToastItem,
} from "./types";
import { api } from "./lib";

function formatRecoveredToast(recovered: string[]): string {
  if (recovered.length === 1) {
    return `Recovered interrupted meeting "${recovered[0]}".`;
  }
  return `Recovered ${recovered.length} interrupted meetings after previous shutdown.`;
}

function resolveInitialMeetingId(
  recordingMeetingId: string | null,
  list: MeetingSummary[]
): string | null {
  if (recordingMeetingId) return recordingMeetingId;
  return list.length > 0 ? list[0].id : null;
}

interface UseAppBootstrapParams {
  settings: AppSettings | null;
  searchQuery: string;
  setSettings: React.Dispatch<React.SetStateAction<AppSettings | null>>;
  setTemplates: React.Dispatch<React.SetStateAction<Template[]>>;
  setSyncTargets: React.Dispatch<React.SetStateAction<SyncTarget[]>>;
  setMeetings: React.Dispatch<React.SetStateAction<MeetingSummary[]>>;
  setAllTags: React.Dispatch<React.SetStateAction<string[]>>;
  setFolders: React.Dispatch<React.SetStateAction<Folder[]>>;
  setActiveMeeting: React.Dispatch<React.SetStateAction<MeetingDetail | null>>;
  setIsRecording: React.Dispatch<React.SetStateAction<boolean>>;
  setIsPaused: React.Dispatch<React.SetStateAction<boolean>>;
  setRecordingMeetingId: React.Dispatch<React.SetStateAction<string | null>>;
  pushToast: (kind: ToastItem["kind"], message: string) => void;
}

export function useAppBootstrap({
  settings,
  searchQuery,
  setSettings,
  setTemplates,
  setSyncTargets,
  setMeetings,
  setAllTags,
  setFolders,
  setActiveMeeting,
  setIsRecording,
  setIsPaused,
  setRecordingMeetingId,
  pushToast,
}: UseAppBootstrapParams) {
  useEffect(() => {
    const theme = settings ? settings.theme : "system";
    if (theme === "light" || theme === "dark") {
      document.documentElement.setAttribute("data-theme", theme);
    } else {
      document.documentElement.removeAttribute("data-theme");
    }
  }, [settings]);

  useEffect(() => {
    (async () => {
      try {
        const [s, tpls, targets, list, tags, folders, recStatus, recovered] = await Promise.all([
          api.getSettings(),
          api.listTemplates(),
          api.listSyncTargets(),
          api.listMeetings(),
          api.listAllTags(),
          api.listFolders(),
          api.getRecordingStatus(),
          api.takeRecoveredMeetings(),
        ]);
        setSettings(s);
        setTemplates(tpls);
        setSyncTargets(targets);
        setMeetings(list);
        setAllTags(tags);
        setFolders(folders);
        setIsRecording(recStatus.isRecording);
        setIsPaused(recStatus.isPaused);
        setRecordingMeetingId(recStatus.meetingId);
        const initialId = resolveInitialMeetingId(recStatus.meetingId, list);
        if (initialId) setActiveMeeting(await api.getMeeting(initialId));
        if (recovered.length > 0) pushToast("info", formatRecoveredToast(recovered));
      } catch (e) {
        pushToast("error", String(e));
      }
    })();
  }, [pushToast]);

  useEffect(() => {
    const t = setTimeout(() => {
      api.listMeetings(searchQuery).then(setMeetings).catch(() => {});
    }, 140);
    return () => clearTimeout(t);
  }, [searchQuery]);
}
