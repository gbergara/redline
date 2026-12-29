// Production service-worker registration (static PWA offline cache). Development builds keep
// the normal Vite HMR behaviour and skip registration so a stale worker never serves dev files.
export function registerServiceWorker(): void {
  if (typeof window === 'undefined' || !('serviceWorker' in navigator)) return;
  if (!import.meta.env.PROD) return;
  const register = () => {
    const swUrl = new URL('sw.js', document.baseURI).href;
    const scope = new URL('./', document.baseURI).href;
    navigator.serviceWorker.register(swUrl, { scope }).catch((err) => {
      console.warn('redline.serviceWorker', err);
    });
  };
  if (document.readyState === 'complete') register();
  else window.addEventListener('load', register, { once: true });
}
