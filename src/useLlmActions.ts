import { useEffect, useRef, useState } from "react";
import type {
  LibraryFilter,
  LibraryQaMessage,
  MeetingDetail,
  MeetingSummary,
  QaErrorState,
  ToastItem,
} from "./types";
import { api } from "./lib";

export interface StreamIdsRefValue {
  enhance?: string;
  qa?: string;
  libqa?: string;
}

function isCancelledError(err: unknown): boolean {
  return String(err).toLowerCase().includes("cancelled");
}

function appendTempUserMessage(
  prev: MeetingDetail | null,
  targetId: string,
  tempUserId: string,
  question: string
): MeetingDetail | null {
  if (!prev || prev.id !== targetId) return prev;
  return {
    ...prev,
    qaMessages: [
      ...prev.qaMessages,
      {
        id: tempUserId,
        meetingId: prev.id,
        role: "user",
        content: question,
        createdAt: new Date().toISOString(),
      },
    ],
  };
}

function removeTempUserMessage(
  prev: MeetingDetail | null,
  targetId: string,
  tempUserId: string
): MeetingDetail | null {
  if (!prev || prev.id !== targetId) return prev;
  return {
    ...prev,
    qaMessages: prev.qaMessages.filter((m) => m.id !== tempUserId),
  };
}

interface UseLlmActionsParams {
  activeMeeting: MeetingDetail | null;
  activeMeetingIdRef: React.MutableRefObject<string | null>;
  setActiveMeeting: React.Dispatch<React.SetStateAction<MeetingDetail | null>>;
  refreshMeetings: () => Promise<MeetingSummary[]>;
  pushToast: (kind: ToastItem["kind"], message: string) => void;
}

export function useLlmActions({
  activeMeeting,
  activeMeetingIdRef,
  setActiveMeeting,
  refreshMeetings,
  pushToast,
}: UseLlmActionsParams) {
  const [enhancingMeetingId, setEnhancingMeetingId] = useState<string | null>(null);
  const [enhanceStreamId, setEnhanceStreamId] = useState<string | null>(null);
  const [enhanceStreamText, setEnhanceStreamText] = useState("");

  const [askingMeetingId, setAskingMeetingId] = useState<string | null>(null);
  const [qaStreamId, setQaStreamId] = useState<string | null>(null);
  const [qaStreamingText, setQaStreamingText] = useState("");
  const [qaError, setQaError] = useState<QaErrorState | null>(null);

  // Cross-meeting library QA ("All meetings" mode in the Ask tab).
  const [libraryMessages, setLibraryMessages] = useState<LibraryQaMessage[]>([]);
  const [libraryStreamId, setLibraryStreamId] = useState<string | null>(null);
  const [libraryStreamingText, setLibraryStreamingText] = useState("");
  const [isAskingLibrary, setIsAskingLibrary] = useState(false);
  const [libraryError, setLibraryError] = useState<{
    question: string;
    message: string;
    filter?: LibraryFilter;
  } | null>(null);

  useEffect(() => {
    let cancelled = false;
    api
      .listLibraryQa()
      .then((msgs) => {
        if (!cancelled) setLibraryMessages(msgs);
      })
      .catch(() => {
        // Library history is best-effort on load.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const activeStreamIdRef = useRef<StreamIdsRefValue>({});
  const enhancingMeetingIdRef = useRef<string | null>(null);
  const askingMeetingIdRef = useRef<string | null>(null);

  useEffect(() => {
    enhancingMeetingIdRef.current = enhancingMeetingId;
  }, [enhancingMeetingId]);

  useEffect(() => {
    askingMeetingIdRef.current = askingMeetingId;
  }, [askingMeetingId]);

  const handleEnhanceNotes = async (templateId: string) => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    const streamId = `enh-${Date.now()}`;
    activeStreamIdRef.current.enhance = streamId;
    setEnhanceStreamId(streamId);
    setEnhancingMeetingId(targetId);
    setEnhanceStreamText("");
    try {
      const updated = await api.enhanceMeetingNotes(targetId, templateId, streamId);
      if (activeMeetingIdRef.current === targetId) setActiveMeeting(updated);
      await refreshMeetings();
    } catch (e) {
      if (isCancelledError(e)) pushToast("info", "Note generation stopped.");
      else pushToast("error", String(e));
    } finally {
      if (activeStreamIdRef.current.enhance === streamId) {
        activeStreamIdRef.current.enhance = undefined;
      }
      setEnhanceStreamId((cur) => (cur === streamId ? null : cur));
      setEnhancingMeetingId((cur) => (cur === targetId ? null : cur));
      setEnhanceStreamText("");
    }
  };

  const handleCancelEnhance = () => {
    const sid = enhanceStreamId || activeStreamIdRef.current.enhance;
    if (sid) api.cancelLlmStream(sid).catch(() => {});
  };

  const handleAskAi = async (question: string) => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    const streamId = `qa-${Date.now()}`;
    const tempUserId = `tmp-${Date.now()}`;
    activeStreamIdRef.current.qa = streamId;
    setQaStreamId(streamId);
    setAskingMeetingId(targetId);
    setQaStreamingText("");
    setQaError((prev) => (prev?.meetingId === targetId ? null : prev));
    setActiveMeeting((prev) => appendTempUserMessage(prev, targetId, tempUserId, question));

    try {
      await api.askMeetingAi(targetId, question, streamId);
      const fresh = await api.getMeeting(targetId);
      if (activeMeetingIdRef.current === targetId) setActiveMeeting(fresh);
    } catch (e) {
      setActiveMeeting((prev) => removeTempUserMessage(prev, targetId, tempUserId));
      if (isCancelledError(e)) pushToast("info", "Ask AI response stopped.");
      else setQaError({ meetingId: targetId, question, message: String(e) });
    } finally {
      if (activeStreamIdRef.current.qa === streamId) {
        activeStreamIdRef.current.qa = undefined;
      }
      setQaStreamId((cur) => (cur === streamId ? null : cur));
      setAskingMeetingId((cur) => (cur === targetId ? null : cur));
      setQaStreamingText("");
    }
  };

  const handleCancelAskAi = () => {
    const sid = qaStreamId || activeStreamIdRef.current.qa;
    if (sid) api.cancelLlmStream(sid).catch(() => {});
  };

  const handleAskLibraryAi = async (question: string, filter?: LibraryFilter) => {
    const streamId = `libqa-${Date.now()}`;
    const tempUserId = `tmp-lib-${Date.now()}`;
    activeStreamIdRef.current.libqa = streamId;
    setLibraryStreamId(streamId);
    setIsAskingLibrary(true);
    setLibraryStreamingText("");
    setLibraryError(null);
    setLibraryMessages((prev) => [
      ...prev,
      {
        id: tempUserId,
        role: "user",
        content: question,
        citations: [],
        createdAt: new Date().toISOString(),
      },
    ]);

    try {
      const assistant = await api.askLibraryAi(question, streamId, filter);
      setLibraryMessages((prev) => [
        ...prev.filter((m) => m.id !== tempUserId),
        {
          id: tempUserId,
          role: "user",
          content: question,
          citations: [],
          createdAt: new Date().toISOString(),
        },
        assistant,
      ]);
    } catch (e) {
      setLibraryMessages((prev) => prev.filter((m) => m.id !== tempUserId));
      if (isCancelledError(e)) pushToast("info", "Ask AI response stopped.");
      else setLibraryError({ question, message: String(e), filter });
    } finally {
      if (activeStreamIdRef.current.libqa === streamId) {
        activeStreamIdRef.current.libqa = undefined;
      }
      setLibraryStreamId((cur) => (cur === streamId ? null : cur));
      setIsAskingLibrary(false);
      setLibraryStreamingText("");
    }
  };

  const handleCancelLibraryAskAi = () => {
    const sid = libraryStreamId || activeStreamIdRef.current.libqa;
    if (sid) api.cancelLlmStream(sid).catch(() => {});
  };

  const handleClearLibraryQa = async () => {
    await api.clearLibraryQa();
    setLibraryError(null);
    setLibraryMessages([]);
  };

  const handleClearQa = async () => {
    if (!activeMeeting) return;
    const targetId = activeMeeting.id;
    await api.clearMeetingQa(targetId);
    setQaError((prev) => (prev?.meetingId === targetId ? null : prev));
    if (activeMeetingIdRef.current === targetId) {
      setActiveMeeting((prev) =>
        prev && prev.id === targetId ? { ...prev, qaMessages: [] } : prev
      );
    }
  };

  return {
    enhancingMeetingId,
    setEnhancingMeetingId,
    setEnhanceStreamId,
    enhanceStreamText,
    setEnhanceStreamText,
    askingMeetingId,
    qaStreamingText,
    setQaStreamingText,
    qaError,
    setQaError,
    activeStreamIdRef,
    enhancingMeetingIdRef,
    askingMeetingIdRef,
    handleEnhanceNotes,
    handleCancelEnhance,
    handleAskAi,
    handleCancelAskAi,
    handleClearQa,
    libraryMessages,
    libraryStreamingText,
    setLibraryStreamingText,
    isAskingLibrary,
    libraryError,
    setLibraryError,
    handleAskLibraryAi,
    handleCancelLibraryAskAi,
    handleClearLibraryQa,
  };
}
