import type { SVGProps } from 'react';

type P = SVGProps<SVGSVGElement>;
const base = (props: P) => ({
  width: 18,
  height: 18,
  viewBox: '0 0 24 24',
  fill: 'none',
  stroke: 'currentColor',
  strokeWidth: 2,
  strokeLinecap: 'round' as const,
  strokeLinejoin: 'round' as const,
  'aria-hidden': true,
  ...props,
});

export const IconPlay = (p: P) => (
  <svg {...base(p)}><polygon points="6 3 20 12 6 21 6 3" fill="currentColor" stroke="none" /></svg>
);
export const IconPause = (p: P) => (
  <svg {...base(p)}><rect x="5" y="4" width="5" height="16" rx="1" fill="currentColor" stroke="none" /><rect x="14" y="4" width="5" height="16" rx="1" fill="currentColor" stroke="none" /></svg>
);
export const IconPrev = (p: P) => (
  <svg {...base(p)}><polygon points="19 20 9 12 19 4 19 20" fill="currentColor" stroke="none" /><line x1="5" y1="19" x2="5" y2="5" /></svg>
);
export const IconNext = (p: P) => (
  <svg {...base(p)}><polygon points="5 4 15 12 5 20 5 4" fill="currentColor" stroke="none" /><line x1="19" y1="5" x2="19" y2="19" /></svg>
);
export const IconReset = (p: P) => (
  <svg {...base(p)}><path d="M3 12a9 9 0 1 0 3-6.7L3 8" /><path d="M3 3v5h5" /></svg>
);
export const IconVideo = (p: P) => (
  <svg {...base(p)}><path d="m16 13 5.2 3.5a.5.5 0 0 0 .8-.4V7.9a.5.5 0 0 0-.8-.4L16 11" /><rect x="2" y="6" width="14" height="12" rx="2" /></svg>
);
export const IconDownload = (p: P) => (
  <svg {...base(p)}><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" /><polyline points="7 10 12 15 17 10" /><line x1="12" y1="15" x2="12" y2="3" /></svg>
);
export const IconBall = (p: P) => (
  <svg {...base(p)}><circle cx="12" cy="12" r="9.5" /><path d="M12 2.5c3 3.2 3 15.8 0 19" /><path d="M2.5 12c3.2-3 15.8-3 19 0" /><path d="M5 5.5c3.4 2.2 5.4 5.6 6 9.5" /><path d="M19 18.5c-3.4-2.2-5.4-5.6-6-9.5" /></svg>
);
export const IconTarget = (p: P) => (
  <svg {...base(p)}><circle cx="12" cy="12" r="9" /><circle cx="12" cy="12" r="5" /><circle cx="12" cy="12" r="1" fill="currentColor" /></svg>
);
export const IconChart = (p: P) => (
  <svg {...base(p)}><line x1="4" y1="20" x2="20" y2="20" /><rect x="5" y="11" width="3.5" height="6" rx="0.8" fill="currentColor" stroke="none" /><rect x="10.25" y="6" width="3.5" height="11" rx="0.8" fill="currentColor" stroke="none" /><rect x="15.5" y="9" width="3.5" height="8" rx="0.8" fill="currentColor" stroke="none" /></svg>
);
export const IconFlame = (p: P) => (
  <svg {...base(p)}><path d="M12 22c4.4 0 7.5-3 7.5-7.2 0-2.8-1.5-5-3.4-6.8-.5 1.4-1.4 2.3-2.4 2.6.3-3.3-1.2-6.4-4.2-8.1.2 2.7-.9 4.6-2.6 6.4C5.4 10.5 4.5 12.5 4.5 14.8 4.5 19 7.6 22 12 22Z" /><path d="M12 22c-1.9 0-3.3-1.4-3.3-3.3 0-1.6 1-2.8 2.2-3.9.4 1.2 1.1 1.9 1.9 2.3.5-.9.8-1.8.8-2.8 1.1 1.1 1.7 2.6 1.7 4.4 0 1.9-1.4 3.3-3.3 3.3Z" /></svg>
);
export const IconList = (p: P) => (
  <svg {...base(p)}><line x1="8" y1="6" x2="21" y2="6" /><line x1="8" y1="12" x2="21" y2="12" /><line x1="8" y1="18" x2="21" y2="18" /><circle cx="3.5" cy="6" r="1.2" fill="currentColor" stroke="none" /><circle cx="3.5" cy="12" r="1.2" fill="currentColor" stroke="none" /><circle cx="3.5" cy="18" r="1.2" fill="currentColor" stroke="none" /></svg>
);
export const IconDatabase = (p: P) => (
  <svg {...base(p)}><ellipse cx="12" cy="5" rx="8" ry="3" /><path d="M4 5v6c0 1.7 3.6 3 8 3s8-1.3 8-3V5" /><path d="M4 11v6c0 1.7 3.6 3 8 3s8-1.3 8-3v-6" /></svg>
);
export const IconTheme = (p: P) => (
  <svg {...base(p)}><circle cx="12" cy="12" r="9" /><path d="M12 3a9 9 0 0 1 0 18Z" fill="currentColor" stroke="none" /></svg>
);
export const IconX = (p: P) => (
  <svg {...base(p)}><line x1="18" y1="6" x2="6" y2="18" /><line x1="6" y1="6" x2="18" y2="18" /></svg>
);
export const IconCheck = (p: P) => (
  <svg {...base(p)}><polyline points="20 6 9 17 4 12" /></svg>
);
export const IconCopy = (p: P) => (
  <svg {...base(p)}><rect x="9" y="9" width="12" height="12" rx="2" /><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" /></svg>
);
export const IconEye = (p: P) => (
  <svg {...base(p)}><path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7-10-7-10-7Z" /><circle cx="12" cy="12" r="3" /></svg>
);
export const IconSpark = (p: P) => (
  <svg {...base(p)}><path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3Z" /><path d="M19 15l.9 2.1L22 18l-2.1.9L19 21l-.9-2.1L16 18l2.1-.9L19 15Z" /></svg>
);
export const IconClock = (p: P) => (
  <svg {...base(p)}><circle cx="12" cy="12" r="9" /><polyline points="12 7 12 12 15.5 14" /></svg>
);
export const IconMap = (p: P) => (
  <svg {...base(p)}><path d="M3 6.5 9 4l6 2.5L21 4v13.5L15 20l-6-2.5L3 20V6.5Z" /><line x1="9" y1="4" x2="9" y2="17.5" /><line x1="15" y1="6.5" x2="15" y2="20" /></svg>
);
export const IconPercent = (p: P) => (
  <svg {...base(p)}><line x1="19" y1="5" x2="5" y2="19" /><circle cx="7" cy="7" r="2.5" /><circle cx="17" cy="17" r="2.5" /></svg>
);
export const IconActivity = (p: P) => (
  <svg {...base(p)}><polyline points="22 12 18 12 15 21 9 3 6 12 2 12" /></svg>
);
export const IconArrowUp = (p: P) => (
  <svg {...base(p)}><line x1="12" y1="19" x2="12" y2="5" /><polyline points="6 11 12 5 18 11" /></svg>
);
export const IconArrowDown = (p: P) => (
  <svg {...base(p)}><line x1="12" y1="5" x2="12" y2="19" /><polyline points="6 13 12 19 18 13" /></svg>
);
export const IconInfo = (p: P) => (
  <svg {...base(p)}><circle cx="12" cy="12" r="9" /><line x1="12" y1="11" x2="12" y2="16" /><circle cx="12" cy="8" r="0.8" fill="currentColor" stroke="none" /></svg>
);
export const IconZap = (p: P) => (
  <svg {...base(p)}><polygon points="13 2 4 14 11 14 10 22 20 10 13 10 13 2" /></svg>
);
export const IconUsers = (p: P) => (
  <svg {...base(p)}><circle cx="9" cy="8" r="3.5" /><path d="M2.5 20c.6-3.4 3.2-5.5 6.5-5.5s5.9 2.1 6.5 5.5" /><circle cx="17" cy="9" r="2.5" /><path d="M17.5 14.6c2.2.5 3.7 2.2 4 4.9" /></svg>
);
export const IconShield = (p: P) => (
  <svg {...base(p)}><path d="M12 22s8-3.5 8-10V5l-8-3-8 3v7c0 6.5 8 10 8 10Z" /></svg>
);
export const IconChevron = (p: P) => (
  <svg {...base(p)}><polyline points="9 6 15 12 9 18" /></svg>
);
export const IconUpload = (p: P) => (
  <svg {...base(p)}><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" /><polyline points="17 8 12 3 7 8" /><line x1="12" y1="3" x2="12" y2="15" /></svg>
);
export const IconFile = (p: P) => (
  <svg {...base(p)}><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Z" /><polyline points="14 2 14 8 20 8" /><line x1="8" y1="13" x2="16" y2="13" /><line x1="8" y1="17" x2="13" y2="17" /></svg>
);
