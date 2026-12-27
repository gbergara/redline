// Original simplified vector flags for the twelve playable powers (clean, geometric, no assets).

import { hash01 } from '../campaign/geo';

export function Flag(props: { tag: string; size?: number; className?: string; muted?: boolean }) {
  const { tag, size = 20, className = '', muted = false } = props;
  const h = size;
  const w = Math.round((size * 3) / 2);
  const inner = (() => {
    switch (tag) {
      case 'USA':
        return (
          <>
            <rect width="30" height="20" fill="#b22234" />
            {[1, 3, 5, 7, 9, 11].map((i) => <rect key={i} y={i * (20 / 13)} width="30" height={20 / 13} fill="#f2efe8" />)}
            <rect width="12" height={(20 / 13) * 7} fill="#1f3a64" />
            {[0, 1, 2, 3].map((r) => [0, 1, 2, 3, 4].map((c) => (
              <circle key={`${r}-${c}`} cx={1.6 + c * 2.2 + (r % 2) * 0.8} cy={1.5 + r * 2.4} r="0.55" fill="#f4efe2" />
            )))}
          </>
        );
      case 'CHN':
        return (
          <>
            <rect width="30" height="20" fill="#c93b3b" />
            <path d="M5 4.2 L5.9 6.8 L8.6 6.9 L6.5 8.5 L7.3 11.1 L5 9.6 L2.7 11.1 L3.5 8.5 L1.4 6.9 L4.1 6.8 Z" fill="#f3d36b" />
            {[[9.4, 3.6], [11, 5.7], [10.6, 8.4], [8.8, 10.1]].map(([x, y], i) => (
              <circle key={i} cx={x} cy={y} r="0.85" fill="#f3d36b" />
            ))}
          </>
        );
      case 'RUS':
        return (
          <>
            <rect width="30" height="6.67" fill="#e9e6df" />
            <rect y="6.67" width="30" height="6.67" fill="#2a4f8a" />
            <rect y="13.34" width="30" height="6.66" fill="#b33a3a" />
          </>
        );
      case 'DEU':
        return (
          <>
            <rect width="30" height="6.67" fill="#1b1c1f" />
            <rect y="6.67" width="30" height="6.67" fill="#c0392f" />
            <rect y="13.34" width="30" height="6.66" fill="#e0b24a" />
          </>
        );
      case 'JPN':
        return (
          <>
            <rect width="30" height="20" fill="#f1eee7" />
            <circle cx="15" cy="10" r="5.3" fill="#bd3a3f" />
          </>
        );
      case 'GBR':
        return (
          <>
            <rect width="30" height="20" fill="#1f3a66" />
            <path d="M0 0 L30 20 M30 0 L0 20" stroke="#f1ede4" strokeWidth="3.1" />
            <path d="M0 0 L30 20 M30 0 L0 20" stroke="#bd3a3f" strokeWidth="1.4" />
            <path d="M15 0 V20 M0 10 H30" stroke="#f1ede4" strokeWidth="4.6" />
            <path d="M15 0 V20 M0 10 H30" stroke="#bd3a3f" strokeWidth="2.6" />
          </>
        );
      case 'FRA':
        return (
          <>
            <rect width="10" height="20" fill="#27447a" />
            <rect x="10" width="10" height="20" fill="#f1eee7" />
            <rect x="20" width="10" height="20" fill="#bd3a3f" />
          </>
        );
      case 'IND':
        return (
          <>
            <rect width="30" height="6.67" fill="#d98a3a" />
            <rect y="6.67" width="30" height="6.67" fill="#f2efe8" />
            <rect y="13.34" width="30" height="6.66" fill="#3f7f55" />
            <circle cx="15" cy="10" r="2.5" fill="none" stroke="#273b73" strokeWidth="0.7" />
            {Array.from({ length: 8 }).map((_, i) => {
              const a = (i / 8) * Math.PI * 2;
              return <line key={i} x1={15} y1={10} x2={15 + Math.cos(a) * 2.4} y2={10 + Math.sin(a) * 2.4} stroke="#273b73" strokeWidth="0.35" />;
            })}
          </>
        );
      case 'BRA':
        return (
          <>
            <rect width="30" height="20" fill="#3c8a5a" />
            <path d="M15 2 L28 10 L15 18 L2 10 Z" fill="#e3c052" />
            <circle cx="15" cy="10" r="3.9" fill="#2c5a9a" />
            <path d="M11.6 9.4 Q15 10.8 18.4 9.8" stroke="#f1ede4" strokeWidth="0.6" fill="none" />
          </>
        );
      case 'TUR':
        return (
          <>
            <rect width="30" height="20" fill="#bb3b3f" />
            <circle cx="13" cy="10" r="4.6" fill="#f2eee6" />
            <circle cx="14.4" cy="10" r="3.7" fill="#bb3b3f" />
            <path d="M19.6 8.6 L20.3 10.3 L22.1 10.4 L20.7 11.5 L21.2 13.2 L19.6 12.2 L18 13.2 L18.5 11.5 L17.1 10.4 L18.9 10.3 Z" fill="#f2eee6" />
          </>
        );
      case 'POL':
        return (
          <>
            <rect width="30" height="10" fill="#f1eee7" />
            <rect y="10" width="30" height="10" fill="#c0392f" />
          </>
        );
      case 'ZAF':
        return (
          <>
            <rect width="30" height="20" fill="#f1ede4" />
            <rect width="30" height="6.6" fill="#c0493e" />
            <rect y="13.4" width="30" height="6.6" fill="#2b4f86" />
            <rect y="6.6" width="30" height="6.8" fill="#e0b24a" />
            <path d="M0 0 L13 10 L0 20 Z" fill="#1d1f22" />
            <path d="M0 3.3 L9.5 10 L0 16.7 Z" fill="#e0b24a" />
            <path d="M0 0 L11.5 10 L0 20" fill="none" stroke="#3c7a56" strokeWidth="3.2" />
            <path d="M0 0 L13 10 L0 20 Z" fill="none" />
          </>
        );
      case 'ESP':
        return (
          <>
            <rect width="30" height="20" fill="#aa151b" />
            <rect y="5" width="30" height="10" fill="#f1bf00" />
            <rect x="6" y="7.6" width="3.2" height="4.8" rx="0.6" fill="#c8322f" stroke="#8d6c1e" strokeWidth="0.5" />
            <rect x="7.2" y="8.5" width="0.9" height="3" fill="#f1bf00" />
          </>
        );
      case 'UKR':
        return (
          <>
            <rect width="30" height="10" fill="#2f6fb2" />
            <rect y="10" width="30" height="10" fill="#e5c23f" />
          </>
        );
      default: {
        const tone = Math.floor(hash01(`flag-${tag}`) * 360);
        return (
          <>
            <rect width="30" height="20" fill={`hsl(${tone}, 22%, 34%)`} />
            <rect y="8" width="30" height="4" fill={`hsl(${tone}, 26%, 52%)`} />
            <circle cx="15" cy="10" r="3.2" fill="rgba(10,14,18,0.35)" />
          </>
        );
      }
    }
  })();
  return (
    <svg className={`flag ${muted ? 'flag-muted' : ''} ${className}`} width={w} height={h} viewBox="0 0 30 20" role="img" aria-hidden="true">
      {inner}
      <rect x="0.4" y="0.4" width="29.2" height="19.2" fill="none" stroke="rgba(0,0,0,0.55)" strokeWidth="0.8" />
    </svg>
  );
}
