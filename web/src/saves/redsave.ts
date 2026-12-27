// .redsave file envelope: 4-byte magic `RLDS`, version u16, reserved u16, payload length u32,
// the worker's snapshot bundle bytes, and a 32-byte SHA-256 over the payload. Import validates
// the envelope and digest, then the worker validates the snapshot build pins before writing.

const MAGIC = [0x52, 0x4c, 0x44, 0x53]; // "RLDS"
const VERSION = 1;
const HEADER_BYTES = 12;
const DIGEST_BYTES = 32;

async function digestBytes(bytes: Uint8Array): Promise<Uint8Array> {
  if (!globalThis.crypto?.subtle) throw new Error('saves.hashUnavailable');
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  const digest = await crypto.subtle.digest('SHA-256', copy.buffer);
  return new Uint8Array(digest);
}

export async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = await digestBytes(bytes);
  let out = '';
  for (const b of digest) out += b.toString(16).padStart(2, '0');
  return out;
}

export async function encodeRedsave(payload: Uint8Array): Promise<Uint8Array> {
  const digest = await digestBytes(payload);
  const out = new Uint8Array(HEADER_BYTES + payload.byteLength + DIGEST_BYTES);
  const view = new DataView(out.buffer);
  out.set(MAGIC, 0);
  view.setUint16(4, VERSION, true);
  view.setUint16(6, 0, true);
  view.setUint32(8, payload.byteLength, true);
  out.set(payload, HEADER_BYTES);
  out.set(digest, HEADER_BYTES + payload.byteLength);
  return out;
}

export async function decodeRedsave(file: Uint8Array): Promise<Uint8Array> {
  if (file.byteLength < HEADER_BYTES + DIGEST_BYTES) throw new Error('saves.badFile');
  if (!MAGIC.every((b, i) => file[i] === b)) throw new Error('saves.badFile');
  const view = new DataView(file.buffer, file.byteOffset, file.byteLength);
  if (view.getUint16(4, true) !== VERSION) throw new Error('saves.badFile');
  const length = view.getUint32(8, true);
  if (length !== file.byteLength - HEADER_BYTES - DIGEST_BYTES) throw new Error('saves.badFile');
  const payload = file.slice(HEADER_BYTES, HEADER_BYTES + length);
  const expected = await digestBytes(payload);
  const got = file.slice(HEADER_BYTES + length);
  let diff = 0;
  for (let i = 0; i < DIGEST_BYTES; i += 1) diff |= expected[i] ^ got[i];
  if (diff !== 0) throw new Error('saves.corrupt');
  return payload;
}
