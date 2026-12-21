// Page views and outgoing links, through rainbowfetch's OpenPanel project. The
// address is sent without its query or #mix, so mixes and timers stay private.
// Off for privacy signals and anywhere but the public site.
const HOST = 'noise.rainbowfetch.com';
const CLIENT_ID = 'dbbe5f03-7162-4756-8b6b-8b6d72a9f486';

export function startAnalytics({ win = window, nav = navigator, doc = document } = {}) {
  if (win.location.hostname !== HOST) return false;
  if (nav.globalPrivacyControl || nav.doNotTrack === '1') return false;

  win.op = win.op || function () { (win.op.q = win.op.q || []).push([].slice.call(arguments)); };
  win.op('init', { clientId: CLIENT_ID, trackScreenViews: false, trackOutgoingLinks: true });
  win.op('screenView', win.location.origin + win.location.pathname);
  const sdk = doc.createElement('script');
  sdk.src = 'https://openpanel.dev/op1.js';
  sdk.async = true;
  doc.head.append(sdk);
  return true;
}

if (typeof window !== 'undefined') startAnalytics();
