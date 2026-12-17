import type { Config } from 'tailwindcss';

const config: Config = {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    extend: {
      colors: {
        graphite: {
          bg: '#09090B',
          surface: '#111114',
          elevated: '#18181B',
          border: '#27272A',
          text: '#F4F4F5',
          muted: '#A1A1AA',
        },
        verdict: {
          allow: '#22C55E',
          escalate: '#F59E0B',
          block: '#EF4444',
        },
      },
      fontFamily: {
        sans: ['"IBM Plex Sans"', 'system-ui', '-apple-system', 'sans-serif'],
        mono: ['"JetBrains Mono"', 'ui-monospace', 'SFMono-Regular', 'monospace'],
      },
    },
  },
  plugins: [],
};

export default config;
