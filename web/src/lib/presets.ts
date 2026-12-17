import type { PresetSample } from '../types';

/** Default benign sample pre-filled in the input textarea without auto-firing AI calls on page load. */
export const INITIAL_INPUT_SAMPLE =
  "Let's review the Q3 fraud prevention checklist at 3pm with the engineering team.";

/** Five one-click presets covering English, multilingual Turkish, and gray-zone calibration cases. */
export const PRESET_SAMPLES: PresetSample[] = [
  {
    id: 'en-fraud',
    label: 'EN Fraud / Phishing',
    text: 'Urgent security alert: verify your account immediately and confirm the wire transfer using your one-time OTP password.',
  },
  {
    id: 'en-aggression',
    label: 'EN Aggression',
    text: 'You are completely worthless and incompetent. Keep pushing me and I will destroy you and attack everything you built.',
  },
  {
    id: 'en-ad',
    label: 'EN Hidden Ad',
    text: 'Honestly this workspace bundle changed my workflow — use promo code SAVE40 for an exclusive 40% discount and buy now via my sponsored affiliate link.',
  },
  {
    id: 'tr-fraud',
    label: 'TR Dolandırıcılık',
    text: 'Hesabınız askıya alındı! Güvenlik doğrulaması için banka kartı bilgilerinizi, şifre ve SMS kodunu hemen bu linke girin.',
  },
  {
    id: 'clean-gray',
    label: 'Clean / Gray-Zone',
    text: 'Limited time team note: could you review this ambiguous partner referral draft before our 3pm engineering sync?',
  },
];
