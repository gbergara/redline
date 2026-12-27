// Character portrait component with responsive WebP variants, lazy loading, caching and a
// painted fallback bust for any missing asset.

import { useEffect, useState } from 'react';
import type { Character } from '../campaign/types';
import { hash01 } from '../campaign/geo';

function portraitUrl(id: string, res: number): string {
  const base = import.meta.env.BASE_URL || './';
  return new URL(`${base}portraits/${id}-${res}.webp`, document.baseURI).href;
}

interface PortraitAvailability { ids: Set<string>; key: Set<string> }
let availPromise: Promise<PortraitAvailability> | null = null;
function loadPortraitAvailability(): Promise<PortraitAvailability> {
  if (!availPromise) {
    const base = import.meta.env.BASE_URL || './';
    const url = new URL(`${base}portraits/available.json`, document.baseURI).href;
    availPromise = fetch(url)
      .then((r) => (r.ok ? r.json() : { ids: [], key: [] }))
      .then((j: { ids?: string[]; key?: string[] }) => ({ ids: new Set(j.ids ?? []), key: new Set(j.key ?? []) }))
      .catch(() => ({ ids: new Set<string>(), key: new Set<string>() }));
  }
  return availPromise;
}
let availCache: PortraitAvailability | null = null;
function usePortraitAvailability(): PortraitAvailability | null {
  const [avail, setAvail] = useState<PortraitAvailability | null>(availCache);
  useEffect(() => {
    if (availCache) return undefined;
    let alive = true;
    void loadPortraitAvailability().then((a) => {
      availCache = a;
      if (alive) setAvail(a);
    });
    return () => { alive = false; };
  }, []);
  return avail;
}

function FallbackBust(props: { character: Character | null; size: number }) {
  const { character, size } = props;
  const h = character ? hash01(`bust-${character.id}`) : 0.5;
  const h2 = character ? hash01(`bust2-${character.id}`) : 0.4;
  const tone = Math.floor(h * 360);
  const skinTone = character?.sex === 'f' ? ['#d9b396', '#c79b7c'] : ['#c9a17f', '#a87f60'];
  const hair = (() => {
    const text = (character?.appearance ?? '').toLowerCase();
    if (text.includes('silver') || text.includes('grey') || text.includes('salt')) return '#9a9a96';
    if (text.includes('blonde')) return '#c9ae7a';
    if (text.includes('red') || text.includes('auburn')) return '#8a4b33';
    return '#2c2622';
  })();
  const cloth = character?.role === 'general' ? '#3f4936' : character?.role === 'leader' ? '#1d2634' : '#252d33';
  const longHair = character?.sex === 'f' || h2 > 0.82;
  return (
    <svg className="portrait-fallback" viewBox="0 0 192 240" width={size} height={Math.round((size * 240) / 192)} aria-hidden="true">
      <defs>
        <radialGradient id={`bg-${character?.id ?? 'x'}`} cx="32%" cy="22%" r="85%">
          <stop offset="0%" stopColor={`hsl(${tone}, 12%, 26%)`} />
          <stop offset="65%" stopColor={`hsl(${tone}, 14%, 15%)`} />
          <stop offset="100%" stopColor="#090d11" />
        </radialGradient>
        <linearGradient id={`skin-${character?.id ?? 'x'}`} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor={skinTone[0]} />
          <stop offset="100%" stopColor={skinTone[1]} />
        </linearGradient>
      </defs>
      <rect width="192" height="240" fill={`url(#bg-${character?.id ?? 'x'})`} />
      {/* shoulders / clothing */}
      <path d="M22 240 L40 192 Q64 174 96 172 Q128 174 152 192 L170 240 Z" fill={cloth} />
      <path d="M82 174 L96 206 L110 174 L102 170 L90 170 Z" fill="rgba(240,233,216,0.82)" />
      <path d="M92 178 L96 206 L100 178 Z" fill={character?.role === 'general' ? '#22261c' : '#5b2f34'} />
      {character?.role === 'general' && (
        <>
          <rect x="42" y="200" width="26" height="6" rx="1" fill="rgba(230,196,120,0.72)" />
          <rect x="124" y="200" width="26" height="6" rx="1" fill="rgba(230,196,120,0.72)" />
          <circle cx="70" cy="218" r="3" fill="#d7b26c" />
          <circle cx="128" cy="220" r="3" fill="#d7b26c" />
        </>
      )}
      {/* neck */}
      <path d="M80 142 L82 184 Q96 194 112 184 L112 142 Z" fill={skinTone[1]} />
      {/* hair behind */}
      {longHair && <path d="M48 112 Q42 44 96 34 Q152 42 146 114 L152 176 Q140 168 134 140 L58 140 Q52 166 42 174 Z" fill={hair} />}
      {/* head */}
      <ellipse cx="96" cy="104" rx="45" ry="55" fill={`url(#skin-${character?.id ?? 'x'})`} />
      {/* shading */}
      <path d="M130 76 Q144 112 126 150 Q116 162 100 160 Q126 146 128 116 Z" fill="rgba(40,22,12,0.22)" />
      <ellipse cx="78" cy="110" rx="13" ry="22" fill="rgba(255,232,200,0.14)" />
      {/* ears */}
      <ellipse cx="50" cy="108" rx="6" ry="11" fill={skinTone[1]} />
      <ellipse cx="142" cy="108" rx="6" ry="11" fill={skinTone[1]} />
      {/* hair front */}
      <path d="M50 92 Q50 46 96 42 Q142 46 142 92 Q132 66 114 62 Q94 70 72 64 Q58 72 50 92 Z" fill={hair} />
      {/* brows / eyes */}
      <path d="M66 95 Q76 90 86 94" fill="none" stroke="#2d2018" strokeWidth="2.2" strokeLinecap="round" />
      <path d="M108 94 Q118 90 128 95" fill="none" stroke="#2d2018" strokeWidth="2.2" strokeLinecap="round" />
      <ellipse cx="77" cy="105" rx="8" ry="4.2" fill="#efe8db" />
      <ellipse cx="117" cy="105" rx="8" ry="4.2" fill="#efe8db" />
      <circle cx="78" cy="105" r="3.2" fill={h2 > 0.5 ? '#4b5d6e' : '#5a4632'} />
      <circle cx="116" cy="105" r="3.2" fill={h2 > 0.5 ? '#4b5d6e' : '#5a4632'} />
      <circle cx="78" cy="105" r="1.4" fill="#1a1512" />
      <circle cx="116" cy="105" r="1.4" fill="#1a1512" />
      <circle cx="79.2" cy="104" r="0.8" fill="#fff" />
      <circle cx="117.2" cy="104" r="0.8" fill="#fff" />
      {/* nose */}
      <path d="M97 106 Q93 122 96 128 Q101 131 106 127" fill="none" stroke="rgba(70,40,25,0.55)" strokeWidth="1.8" strokeLinecap="round" />
      <path d="M99 110 L100 124" stroke="rgba(255,238,214,0.4)" strokeWidth="1.4" strokeLinecap="round" />
      {/* lips */}
      <path d="M83 141 Q96 135 110 141 Q98 146 83 141 Z" fill="#8e4a4f" />
      <path d="M85 142 Q96 150 108 142 Q96 146 85 142 Z" fill="#a55b60" />
      {/* rim light */}
      <path d="M138 70 Q150 102 138 144" fill="none" stroke="rgba(240,215,170,0.30)" strokeWidth="2.4" />
      <rect width="192" height="240" fill="url(#vignette)" opacity="0.0" />
    </svg>
  );
}

export function Portrait(props: {
  character: Character | null;
  size?: number;
  className?: string;
  eager?: boolean;
  onClick?: () => void;
  title?: string;
}) {
  const { character, size = 96, className = '', eager = false, onClick, title } = props;
  const [failed, setFailed] = useState<string | null>(null);
  const avail = usePortraitAvailability();
  if (!character) {
    return (
      <div className={`portrait portrait-empty ${className}`} style={{ width: size, height: Math.round((size * 5) / 4) }}>
        <span className="portrait-empty-mark" aria-hidden="true">◈</span>
      </div>
    );
  }
  const id = character.portrait || character.id;
  const canUse384 = size >= 260 && character.key && !!avail?.key.has(id);
  const res = canUse384 ? 384 : 192;
  const height = Math.round((size * 5) / 4);
  const src = portraitUrl(id, res);
  const available = !!avail?.ids.has(id);
  const broken = failed === src || !available;
  const img = broken ? (
    <FallbackBust character={character} size={size} />
  ) : (
    <img
      src={src}
      width={size}
      height={height}
      alt={title ?? `${character.name}, ${character.title}`}
      loading={eager ? 'eager' : 'lazy'}
      decoding="async"
      draggable={false}
      onError={() => setFailed(src)}
    />
  );
  const cls = `portrait portrait-${size} ${character.role === 'general' ? 'portrait-military' : 'portrait-civil'} ${className}`;
  if (onClick) {
    return (
      <button type="button" className={`${cls} portrait-btn`} style={{ width: size, height }} onClick={onClick} title={title ?? character.name}>
        {img}
      </button>
    );
  }
  return (
    <div className={cls} style={{ width: size, height }} title={title ?? character.name}>
      {img}
    </div>
  );
}
