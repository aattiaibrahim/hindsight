import type { ReactNode } from "react";

/** The side menu's own icons: solid shapes, drawn for it on a 24px grid. */
const SHAPES = {
  clips: <path fillRule="evenodd" d="M5 4h14a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H5a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3Zm5 4.8v6.4a.8.8 0 0 0 1.2.7l5.3-3.2a.8.8 0 0 0 0-1.4l-5.3-3.2a.8.8 0 0 0-1.2.7Z" />,
  collections: <path d="M2 7a3 3 0 0 1 3-3h3.8a2 2 0 0 1 1.5.7L11.9 6.5H19a3 3 0 0 1 3 3V17a3 3 0 0 1-3 3H5a3 3 0 0 1-3-3Z" />,
  montage: <path d="M2.5 11h19v7a3 3 0 0 1-3 3h-13a3 3 0 0 1-3-3ZM2.3 9.3 1.9 7.7a2.4 2.4 0 0 1 1.7-2.9l2-.5 2.3 3.5ZM7.5 3.8l4-1 2.3 3.5-4 1ZM13.4 2.3l3.6-.9a2.4 2.4 0 0 1 2.9 1.7l.4 1.6-4.6 1.2Z" />,
  stats: <><rect x="3" y="12" width="4.6" height="9" rx="1.5" /><rect x="9.7" y="3" width="4.6" height="18" rx="1.5" /><rect x="16.4" y="8" width="4.6" height="13" rx="1.5" /></>,
  sensitivity: <path fillRule="evenodd" d="M13.4 2.9a1.4 1.4 0 0 0-2.8 0v1.3a8 8 0 0 0-6.4 6.4H2.9a1.4 1.4 0 0 0 0 2.8h1.3a8 8 0 0 0 6.4 6.4v1.3a1.4 1.4 0 0 0 2.8 0v-1.3a8 8 0 0 0 6.4-6.4h1.3a1.4 1.4 0 0 0 0-2.8h-1.3a8 8 0 0 0-6.4-6.4ZM12 6.8a5.2 5.2 0 1 1 0 10.4 5.2 5.2 0 0 1 0-10.4Zm0 3.2a2 2 0 1 0 0 4 2 2 0 0 0 0-4Z" />,
  look: <path fillRule="evenodd" d="M5 3h14a3 3 0 0 1 3 3v12a3 3 0 0 1-3 3H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3Zm11.3 6.9-5.1 5.1-2.5-2.5a1.2 1.2 0 0 1 1.7-1.7l.8.8 3.4-3.4a1.2 1.2 0 0 1 1.7 1.7Z" />,
  live: (
    <>
      <circle cx="12" cy="12" r="3.2" />
      <path d="M7.4 16.6a6.5 6.5 0 0 1 0-9.2M16.6 7.4a6.5 6.5 0 0 1 0 9.2M4.2 19.8a11 11 0 0 1 0-15.6M19.8 4.2a11 11 0 0 1 0 15.6" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" />
    </>
  ),
  performance: <path fillRule="evenodd" d="M12 3.5a10 10 0 0 0-8.7 15 2.6 2.6 0 0 0 2.3 1.3h12.8a2.6 2.6 0 0 0 2.3-1.3A10 10 0 0 0 12 3.5Zm4.9 5.2a.9.9 0 0 1 .1 1.2l-3 4.2a2.3 2.3 0 1 1-1.3-1.3l3-4a.9.9 0 0 1 1.2-.1Z" />,
  notifications: <path d="M12 2a6.5 6.5 0 0 0-6.5 6.5c0 4-1.2 5.8-2.3 7A1.3 1.3 0 0 0 4.2 17.7h15.6a1.3 1.3 0 0 0 1-2.2c-1.1-1.2-2.3-3-2.3-7A6.5 6.5 0 0 0 12 2ZM9.2 19.2a2.9 2.9 0 0 0 5.6 0Z" />,
  settings: <path fillRule="evenodd" d="M10.1 2.9A1.5 1.5 0 0 1 11.6 1.6h.8a1.5 1.5 0 0 1 1.5 1.3l.2 1.5 1.7.7 1.2-.9a1.5 1.5 0 0 1 2 .1l.6.6a1.5 1.5 0 0 1 .1 2l-.9 1.2.7 1.7 1.5.2a1.5 1.5 0 0 1 1.3 1.5v.8a1.5 1.5 0 0 1-1.3 1.5l-1.5.2-.7 1.7.9 1.2a1.5 1.5 0 0 1-.1 2l-.6.6a1.5 1.5 0 0 1-2 .1l-1.2-.9-1.7.7-.2 1.5a1.5 1.5 0 0 1-1.5 1.3h-.8a1.5 1.5 0 0 1-1.5-1.3l-.2-1.5-1.7-.7-1.2.9a1.5 1.5 0 0 1-2-.1l-.6-.6a1.5 1.5 0 0 1-.1-2l.9-1.2-.7-1.7-1.5-.2a1.5 1.5 0 0 1-1.3-1.5v-.8a1.5 1.5 0 0 1 1.3-1.5l1.5-.2.7-1.7-.9-1.2a1.5 1.5 0 0 1 .1-2l.6-.6a1.5 1.5 0 0 1 2-.1l1.2.9 1.7-.7ZM12 8.3a3.7 3.7 0 1 0 0 7.4 3.7 3.7 0 0 0 0-7.4Z" />,
  ready: <><path fillRule="evenodd" d="M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20Zm0 2.4a7.6 7.6 0 1 1 0 15.2 7.6 7.6 0 0 1 0-15.2Z" /><circle cx="12" cy="12" r="4" /></>,
  warn: <path fillRule="evenodd" d="M9.7 3.7a2.7 2.7 0 0 1 4.6 0l7.6 13a2.7 2.7 0 0 1-2.3 4H4.4a2.7 2.7 0 0 1-2.3-4ZM10.8 8.5v5a1.2 1.2 0 0 0 2.4 0v-5a1.2 1.2 0 0 0-2.4 0ZM12 15.8a1.3 1.3 0 1 0 0 2.6 1.3 1.3 0 0 0 0-2.6Z" />,
} satisfies Record<string, ReactNode>;

export type NavIconName = keyof typeof SHAPES;

export function NavIcon({ name, size = 18 }: { name: NavIconName; size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="currentColor" aria-hidden="true">
      {SHAPES[name]}
    </svg>
  );
}
