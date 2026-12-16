export interface LanguageOption {
  code: string;
  label: string;
}

export const AUDIO_LANGUAGES: LanguageOption[] = [
  { code: "auto", label: "Auto-detect" },
  { code: "en", label: "English" },
  { code: "id", label: "Bahasa Indonesia" },
  { code: "vi", label: "Vietnamese" },
  { code: "es", label: "Spanish" },
  { code: "fr", label: "French" },
  { code: "de", label: "German" },
  { code: "ja", label: "Japanese" },
  { code: "ko", label: "Korean" },
  { code: "zh", label: "Chinese" },
];

export const SUMMARY_LANGUAGES: LanguageOption[] = [
  { code: "same", label: "Match transcript" },
  { code: "English", label: "English" },
  { code: "Bahasa Indonesia", label: "Bahasa Indonesia" },
  { code: "Vietnamese", label: "Vietnamese" },
  { code: "Spanish", label: "Spanish" },
  { code: "French", label: "French" },
  { code: "German", label: "German" },
  { code: "Japanese", label: "Japanese" },
  { code: "Korean", label: "Korean" },
  { code: "Chinese", label: "Chinese" },
];
