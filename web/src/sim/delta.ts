// Minimal decoder for the WorldDelta frame header (crates/dzygar-proto/src/delta.rs):
// magic "RLDL", rev_before u32, rev_after u32, tick u64, section count u16, then per section
// kind u16, logical bit length u32, word count u32, words u64 LE. The UI mirror uses it as a
// revision fence and to report changed-row counts without copying the world.

export interface DeltaFrame {
  revBefore: number;
  revAfter: number;
  tick: number;
  sections: number;
  changedRows: number;
}

const MAGIC = [0x52, 0x4c, 0x44, 0x4c]; // "RLDL"
const HEADER_BYTES = 22;
const SECTION_HEAD_BYTES = 10;

function popcount64(word: bigint): number {
  let w = word & 0xffffffffffffffffn;
  let count = 0;
  while (w !== 0n) {
    w &= w - 1n;
    count += 1;
  }
  return count;
}

function popcountMasked(word: bigint, bits: number): number {
  if (bits <= 0) return 0;
  if (bits >= 64) return popcount64(word);
  const mask = (1n << BigInt(bits)) - 1n;
  return popcount64(word & mask);
}

export function decodeDeltaFrame(bytes: Uint8Array): DeltaFrame {
  if (bytes.byteLength < HEADER_BYTES) throw new Error('delta.truncated');
  if (!MAGIC.every((b, i) => bytes[i] === b)) throw new Error('delta.badMagic');
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const revBefore = view.getUint32(4, true);
  const revAfter = view.getUint32(8, true);
  const tick = Number(view.getBigUint64(12, true));
  const count = view.getUint16(20, true);
  if (count > 64) throw new Error('delta.tooManySections');
  let pos = HEADER_BYTES;
  let changedRows = 0;
  for (let s = 0; s < count; s += 1) {
    if (pos + SECTION_HEAD_BYTES > bytes.byteLength) throw new Error('delta.truncated');
    // kind at pos, bit length at pos+2, word count at pos+6
    const bitLen = view.getUint32(pos + 2, true);
    const words = view.getUint32(pos + 6, true);
    pos += SECTION_HEAD_BYTES;
    if (words * 8 > bytes.byteLength - pos) throw new Error('delta.truncated');
    for (let w = 0; w < words; w += 1) {
      const word = view.getBigUint64(pos, true);
      pos += 8;
      const remaining = bitLen - w * 64;
      changedRows += popcountMasked(word, Math.min(64, remaining));
    }
  }
  if (pos !== bytes.byteLength) throw new Error('delta.trailingBytes');
  return { revBefore, revAfter, tick, sections: count, changedRows };
}
