import { useEffect, useState } from "react";
import type { Speaker, TranscriptSegment } from "../../types";

export function useSpeakerEditing({
  meetingId,
  speakers,
  selectedSpeaker,
  setSelectedSpeaker,
  voiceprintReady = false,
  onRenameSpeaker,
  onMergeSpeakers,
}: {
  meetingId: string;
  speakers: Speaker[];
  selectedSpeaker: string | null;
  setSelectedSpeaker: (key: string | null) => void;
  voiceprintReady?: boolean;
  onRenameSpeaker: (
    speakerKey: string,
    newName: string,
    rememberVoice?: boolean
  ) => Promise<void>;
  onMergeSpeakers: (fromSpeakerKey: string, intoSpeakerKey: string) => Promise<void>;
}) {
  const [editingSpeaker, setEditingSpeaker] = useState<Speaker | null>(null);
  const [speakerDraft, setSpeakerDraft] = useState("");
  const [rememberVoice, setRememberVoice] = useState(false);
  const [mergeTargetKey, setMergeTargetKey] = useState("");

  useEffect(() => {
    setEditingSpeaker(null);
  }, [meetingId]);

  useEffect(() => {
    if (!editingSpeaker) {
      setMergeTargetKey("");
      return;
    }
    const firstOther = speakers.find((s) => s.speakerKey !== editingSpeaker.speakerKey);
    setMergeTargetKey(firstOther?.speakerKey ?? "");
  }, [editingSpeaker, speakers]);

  const mergeTargets = editingSpeaker
    ? speakers.filter((s) => s.speakerKey !== editingSpeaker.speakerKey)
    : [];
  const effectiveMergeTarget = mergeTargets.some((s) => s.speakerKey === mergeTargetKey)
    ? mergeTargetKey
    : mergeTargets[0]?.speakerKey ?? "";

  const handleSaveSpeaker = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editingSpeaker || !speakerDraft.trim()) return;
    const enroll = editingSpeaker.speakerKey !== "you" && voiceprintReady ? rememberVoice : false;
    await onRenameSpeaker(editingSpeaker.speakerKey, speakerDraft.trim(), enroll);
    setEditingSpeaker(null);
  };

  const handleMergeSpeaker = async () => {
    if (!editingSpeaker || !effectiveMergeTarget) return;
    const fromKey = editingSpeaker.speakerKey;
    await onMergeSpeakers(fromKey, effectiveMergeTarget);
    if (selectedSpeaker === fromKey) setSelectedSpeaker(null);
    setEditingSpeaker(null);
  };

  const startEditSpeaker = (sp: Speaker) => {
    setEditingSpeaker(sp);
    setSpeakerDraft(sp.displayName);
    setRememberVoice(voiceprintReady && sp.speakerKey !== "you");
  };

  return {
    editingSpeaker,
    speakerDraft,
    setSpeakerDraft,
    rememberVoice,
    setRememberVoice,
    setMergeTargetKey,
    mergeTargets,
    effectiveMergeTarget,
    startEditSpeaker,
    cancelEditSpeaker: () => setEditingSpeaker(null),
    handleSaveSpeaker,
    handleMergeSpeaker,
  };
}

export function useSegmentEditing({
  meetingId,
  onAddSpeaker,
  onUpdateSegment,
}: {
  meetingId: string;
  onAddSpeaker: (displayName: string) => Promise<Speaker | null>;
  onUpdateSegment: (
    segmentId: string,
    patch: { text?: string; speakerKey?: string }
  ) => Promise<void>;
}) {
  const [editingSegmentId, setEditingSegmentId] = useState<string | null>(null);
  const [segDraftText, setSegDraftText] = useState("");
  const [segDraftSpeakerKey, setSegDraftSpeakerKey] = useState("");
  const [isAddingSegSpeaker, setIsAddingSegSpeaker] = useState(false);
  const [newSegSpeakerName, setNewSegSpeakerName] = useState("");
  const [savingSegment, setSavingSegment] = useState(false);

  useEffect(() => {
    setEditingSegmentId(null);
    setIsAddingSegSpeaker(false);
    setNewSegSpeakerName("");
  }, [meetingId]);

  const handleAddInlineSpeaker = async () => {
    const trimmed = newSegSpeakerName.trim();
    if (!trimmed) return;
    const created = await onAddSpeaker(trimmed);
    if (created) {
      setSegDraftSpeakerKey(created.speakerKey);
      setIsAddingSegSpeaker(false);
      setNewSegSpeakerName("");
    }
  };

  const handleSaveSegment = async (segmentId: string) => {
    const trimmed = segDraftText.trim();
    if (!trimmed || savingSegment) return;
    setSavingSegment(true);
    try {
      await onUpdateSegment(segmentId, { text: trimmed, speakerKey: segDraftSpeakerKey });
      setEditingSegmentId(null);
      setIsAddingSegSpeaker(false);
      setNewSegSpeakerName("");
    } finally {
      setSavingSegment(false);
    }
  };

  const startEditSegment = (seg: TranscriptSegment) => {
    setEditingSegmentId(seg.id);
    setSegDraftText(seg.text);
    setSegDraftSpeakerKey(seg.speakerKey);
    setIsAddingSegSpeaker(false);
    setNewSegSpeakerName("");
  };

  const cancelEditSegment = () => {
    setEditingSegmentId(null);
    setIsAddingSegSpeaker(false);
    setNewSegSpeakerName("");
  };

  return {
    editingSegmentId,
    segDraftText,
    setSegDraftText,
    segDraftSpeakerKey,
    setSegDraftSpeakerKey,
    isAddingSegSpeaker,
    setIsAddingSegSpeaker,
    newSegSpeakerName,
    setNewSegSpeakerName,
    savingSegment,
    handleAddInlineSpeaker,
    handleSaveSegment,
    startEditSegment,
    cancelEditSegment,
  };
}
