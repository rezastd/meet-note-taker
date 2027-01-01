import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { MeetingDetail, Speaker } from "../../types";
import { SpeakerBar } from "./SpeakerControls";

const youSpeaker: Speaker = {
  id: "s-you",
  meetingId: "m1",
  speakerKey: "you",
  displayName: "You",
  color: "#1F5E4B",
};

const remoteSpeaker: Speaker = {
  id: "s-r0",
  meetingId: "m1",
  speakerKey: "remote_0",
  displayName: "Speaker 1",
  color: "#3B6E8C",
  suggestedSpeakerName: "Elena",
  suggestedConfidence: 0.65,
};

function makeMeeting(speakers: Speaker[] = [youSpeaker, remoteSpeaker]): MeetingDetail {
  return {
    id: "m1",
    title: "Design Review",
    createdAt: "2026-12-31T00:00:00Z",
    updatedAt: "2026-12-31T00:00:00Z",
    durationSecs: 120,
    status: "ready",
    audioPath: null,
    localOnly: true,
    language: "auto",
    summaryLanguage: "same",
    templateId: "tpl-general",
    manualNotes: "",
    enhancedNotes: "",
    sourceType: "live",
    tags: [],
    folderId: null,
    speakers,
    segments: [],
    qaMessages: [],
    actionItems: [],
    calendarEventId: null,
    bookmarks: [],
  };
}

describe("SpeakerBar voiceprint controls", () => {
  it("accepts and dismisses a medium-confidence speaker suggestion chip", () => {
    const onAcceptSuggestion = vi.fn();
    const onDismissSuggestion = vi.fn();

    render(
      <SpeakerBar
        meeting={makeMeeting()}
        filteredCount={0}
        transcriptSearch=""
        transcriptionProgress={null}
        selectedSpeaker={null}
        editingSpeaker={null}
        speakerDraft=""
        mergeTargets={[]}
        effectiveMergeTarget=""
        onChangeSearch={vi.fn()}
        onRetranscribe={vi.fn()}
        onSelectSpeaker={vi.fn()}
        onStartEditSpeaker={vi.fn()}
        onChangeSpeakerDraft={vi.fn()}
        onChangeMergeTarget={vi.fn()}
        onSaveSpeaker={vi.fn()}
        onMergeSpeaker={vi.fn()}
        onCancelEditSpeaker={vi.fn()}
        onAcceptSuggestion={onAcceptSuggestion}
        onDismissSuggestion={onDismissSuggestion}
      />
    );

    fireEvent.click(screen.getByRole("button", { name: "Elena?" }));
    expect(onAcceptSuggestion).toHaveBeenCalledWith(remoteSpeaker);

    fireEvent.click(screen.getByRole("button", { name: "Dismiss suggestion Elena" }));
    expect(onDismissSuggestion).toHaveBeenCalledWith("remote_0");
  });

  it("shows the Remember voice offline checkbox for remote speakers only when ready", () => {
    const onChangeRememberVoice = vi.fn();
    const { rerender } = render(
      <SpeakerBar
        meeting={makeMeeting()}
        filteredCount={0}
        transcriptSearch=""
        transcriptionProgress={null}
        selectedSpeaker={null}
        editingSpeaker={remoteSpeaker}
        speakerDraft="Elena"
        voiceprintReady={true}
        rememberVoice={true}
        mergeTargets={[]}
        effectiveMergeTarget=""
        onChangeSearch={vi.fn()}
        onRetranscribe={vi.fn()}
        onSelectSpeaker={vi.fn()}
        onStartEditSpeaker={vi.fn()}
        onChangeSpeakerDraft={vi.fn()}
        onChangeRememberVoice={onChangeRememberVoice}
        onChangeMergeTarget={vi.fn()}
        onSaveSpeaker={vi.fn()}
        onMergeSpeaker={vi.fn()}
        onCancelEditSpeaker={vi.fn()}
      />
    );

    const checkbox = screen.getByLabelText("Remember voice offline") as HTMLInputElement;
    expect(checkbox.checked).toBe(true);
    fireEvent.click(checkbox);
    expect(onChangeRememberVoice).toHaveBeenCalledWith(false);

    rerender(
      <SpeakerBar
        meeting={makeMeeting()}
        filteredCount={0}
        transcriptSearch=""
        transcriptionProgress={null}
        selectedSpeaker={null}
        editingSpeaker={youSpeaker}
        speakerDraft="You"
        voiceprintReady={true}
        rememberVoice={true}
        mergeTargets={[]}
        effectiveMergeTarget=""
        onChangeSearch={vi.fn()}
        onRetranscribe={vi.fn()}
        onSelectSpeaker={vi.fn()}
        onStartEditSpeaker={vi.fn()}
        onChangeSpeakerDraft={vi.fn()}
        onChangeRememberVoice={onChangeRememberVoice}
        onChangeMergeTarget={vi.fn()}
        onSaveSpeaker={vi.fn()}
        onMergeSpeaker={vi.fn()}
        onCancelEditSpeaker={vi.fn()}
      />
    );

    expect(screen.queryByLabelText("Remember voice offline")).toBeNull();
  });
});
