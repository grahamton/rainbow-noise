// Applies the saved font before anything is drawn. A file, not an inline script,
// so the content security policy can refuse inline ones.
try {
  const font = localStorage.getItem('rainbow-noise-font');
  if (font) document.documentElement.dataset.font = font;
} catch {}
