import { useEffect, useRef, useState } from "react";
import type { MeetingDetail, MeetingPatch } from "../../types";

export type WorkspaceViewMode = "enhanced" | "manual" | "split";

interface DirtyFlags {
  title: boolean;
  manual: boolean;
  enhanced: boolean;
}

export function resolveInitialViewMode(meeting: MeetingDetail): WorkspaceViewMode {
  if (meeting.status === "recording") return "manual";
  return meeting.enhancedNotes.trim() ? "enhanced" : "manual";
}

function buildDirtyPatch(
  dirty: DirtyFlags,
  drafts: { title: string; manual: string; enhanced: string }
): MeetingPatch {
  const patch: MeetingPatch = {};
  if (dirty.title && drafts.title.trim()) {
    patch.title = drafts.title.trim();
  }
  if (dirty.manual) {
    patch.manualNotes = drafts.manual;
  }
  if (dirty.enhanced) {
    patch.enhancedNotes = drafts.enhanced;
  }
  return patch;
}

function clearTimerRef(timerRef: React.MutableRefObject<ReturnType<typeof setTimeout> | null>) {
  if (timerRef.current) {
    clearTimeout(timerRef.current);
    timerRef.current = null;
  }
}

export function useWorkspaceDrafts({
  meeting,
  onUpdateMeeting,
}: {
  meeting: MeetingDetail;
  onUpdateMeeting: (meetingId: string, patch: MeetingPatch) => Promise<void>;
}) {
  const [title, setTitle] = useState(meeting.title);
  const [manualNotes, setManualNotes] = useState(meeting.manualNotes);
  const [enhancedNotes, setEnhancedNotes] = useState(meeting.enhancedNotes);
  const [viewMode, setViewMode] = useState<WorkspaceViewMode>(() =>
    resolveInitialViewMode(meeting)
  );
  const [editingEnhanced, setEditingEnhanced] = useState(false);

  const currentIdRef = useRef(meeting.id);
  const titleDraftRef = useRef(meeting.title);
  const manualDraftRef = useRef(meeting.manualNotes);
  const enhancedDraftRef = useRef(meeting.enhancedNotes);
  const editingEnhancedRef = useRef(false);
  const dirtyRef = useRef<DirtyFlags>({ title: false, manual: false, enhanced: false });
  const titleTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const manualTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const onUpdateRef = useRef(onUpdateMeeting);
  onUpdateRef.current = onUpdateMeeting;

  const flushDirtyForId = (targetId: string) => {
    clearTimerRef(titleTimerRef);
    clearTimerRef(manualTimerRef);
    const patch = buildDirtyPatch(dirtyRef.current, {
      title: titleDraftRef.current,
      manual: manualDraftRef.current,
      enhanced: enhancedDraftRef.current,
    });
    dirtyRef.current = { title: false, manual: false, enhanced: false };
    if (Object.keys(patch).length > 0) {
      void onUpdateRef.current(targetId, patch);
    }
  };

  useEffect(() => {
    const prevId = currentIdRef.current;
    if (prevId && prevId !== meeting.id) {
      flushDirtyForId(prevId);
    }
    currentIdRef.current = meeting.id;
    titleDraftRef.current = meeting.title;
    manualDraftRef.current = meeting.manualNotes;
    enhancedDraftRef.current = meeting.enhancedNotes;
    editingEnhancedRef.current = false;
    dirtyRef.current = { title: false, manual: false, enhanced: false };

    setTitle(meeting.title);
    setManualNotes(meeting.manualNotes);
    setEnhancedNotes(meeting.enhancedNotes);
    setEditingEnhanced(false);
    setViewMode(resolveInitialViewMode(meeting));
  }, [meeting.id]);

  useEffect(() => () => flushDirtyForId(currentIdRef.current), []);

  useEffect(() => {
    if (!dirtyRef.current.title) {
      setTitle(meeting.title);
      titleDraftRef.current = meeting.title;
    }
  }, [meeting.title]);

  useEffect(() => {
    if (!dirtyRef.current.manual) {
      setManualNotes(meeting.manualNotes);
      manualDraftRef.current = meeting.manualNotes;
    }
  }, [meeting.manualNotes]);

  useEffect(() => {
    if (!editingEnhancedRef.current && !dirtyRef.current.enhanced) {
      setEnhancedNotes(meeting.enhancedNotes);
      enhancedDraftRef.current = meeting.enhancedNotes;
    }
  }, [meeting.enhancedNotes]);

  useEffect(() => {
    const onBookmark = (evt: Event) => {
      const detail = (evt as CustomEvent<{ meetingId: string; formattedLine: string }>).detail;
      if (!detail || detail.meetingId !== currentIdRef.current) return;
      if (!dirtyRef.current.manual) return;
      const line = detail.formattedLine;
      const next = manualDraftRef.current.trim()
        ? `${manualDraftRef.current.trimEnd()}\n${line}`
        : line;
      manualDraftRef.current = next;
      setManualNotes(next);
    };
    window.addEventListener("folio:bookmark-added", onBookmark);
    return () => window.removeEventListener("folio:bookmark-added", onBookmark);
  }, []);

  const handleTitleChange = (val: string) => {
    setTitle(val);
    titleDraftRef.current = val;
    dirtyRef.current.title = true;
    clearTimerRef(titleTimerRef);
    const targetId = meeting.id;
    titleTimerRef.current = setTimeout(() => {
      titleTimerRef.current = null;
      if (dirtyRef.current.title && val.trim()) {
        dirtyRef.current.title = false;
        void onUpdateRef.current(targetId, { title: val.trim() });
      }
    }, 500);
  };

  const handleManualNotesChange = (val: string) => {
    setManualNotes(val);
    manualDraftRef.current = val;
    dirtyRef.current.manual = true;
    clearTimerRef(manualTimerRef);
    const targetId = meeting.id;
    manualTimerRef.current = setTimeout(() => {
      manualTimerRef.current = null;
      if (dirtyRef.current.manual) {
        dirtyRef.current.manual = false;
        void onUpdateRef.current(targetId, { manualNotes: manualDraftRef.current });
      }
    }, 500);
  };

  const handleEnhancedNotesChange = (val: string) => {
    setEnhancedNotes(val);
    enhancedDraftRef.current = val;
    dirtyRef.current.enhanced = true;
  };

  const toggleEnhancedEditing = () => {
    if (editingEnhanced) {
      editingEnhancedRef.current = false;
      dirtyRef.current.enhanced = false;
      void onUpdateMeeting(meeting.id, { enhancedNotes });
    } else {
      editingEnhancedRef.current = true;
    }
    setEditingEnhanced(!editingEnhanced);
  };

  return {
    title,
    manualNotes,
    enhancedNotes,
    viewMode,
    setViewMode,
    editingEnhanced,
    handleTitleChange,
    handleManualNotesChange,
    handleEnhancedNotesChange,
    toggleEnhancedEditing,
  };
}
