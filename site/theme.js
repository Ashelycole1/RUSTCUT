/* Loaded before the page paints, so a saved light theme never flashes dark first. */
try { if (localStorage.getItem('theme') === 'light') document.documentElement.dataset.theme = 'light'; } catch {}
