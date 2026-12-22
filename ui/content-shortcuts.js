(() => {
  if (window.__franciumContentShortcutsLoaded) return;
  window.__franciumContentShortcutsLoaded = true;

  const post = message => window.ipc?.postMessage(JSON.stringify(message));

  const shortcut = event => {
    const key = event.key.toLowerCase();
    const control = event.ctrlKey;
    const shift = event.shiftKey;
    const alt = event.altKey;
    // Never intercept Ctrl+C/V/X/A/Z or normal typing
    if (event.ctrlKey && event.key.toLowerCase() >= 'a' && event.key.toLowerCase() <= 'z') return;
    if (event.key === 'c' && event.ctrlKey) return;
    if (event.key === 'v' && event.ctrlKey) return;
    if (event.key === 'x' && event.ctrlKey) return;
    if (event.key === 'a' && event.ctrlKey) return;
    if (event.key === 'z' && event.ctrlKey) return;
    if (event.key === 'y' && event.ctrlKey) return;
    if ((event.key === '0' || event.key === ')' ) && event.ctrlKey) return;

    if (alt && !control) {
      if (key === "arrowleft") return post({ cmd: "shortcut", command: "back" });
      if (key === "arrowright") return post({ cmd: "shortcut", command: "forward" });
      return;
    }
    if (control && !event.altKey) {
      if (shift) {
        // Ctrl+Shift+T = undo close, Ctrl+Shift+R = reader toggle
        if (key === "t") return post({ cmd: "shortcut", command: "undo-close" });
        if (key === "r") return post({ cmd: "shortcut", command: "reader-toggle" });
        return;
      }
      // Ctrl combinations (no alt, no shift)
      if (key === "t") return post({ cmd: "shortcut", command: "new" });
      if (key === "w") return post({ cmd: "shortcut", command: "close-active" });
      if (key === "l") return post({ cmd: "shortcut", command: "focus" });
      if (key === "k") return post({ cmd: "shortcut", command: "search-tabs" });
      if (key === "tab") return post({ cmd: "shortcut", command: "next" });
      if (key === "r") return post({ cmd: "shortcut", command: "reload" });
      if (key === "f") return post({ cmd: "shortcut", command: "find" });
      if (key === "p") return post({ cmd: "shortcut", command: "print" });
      if (key === "=" || key === "+") return post({ cmd: "shortcut", command: "zoom-in" });
      if (key === "-") return post({ cmd: "shortcut", command: "zoom-out" });
      if (key === "0") return post({ cmd: "shortcut", command: "zoom-reset" });
    }
    // Fkeys without control
    if (!control && !alt && !shift) {
      if (key === "F5") return post({ cmd: "shortcut", command: "reload" });
      if (key === "F11") return post({ cmd: "shortcut", command: "focus-mode" });
      if (key === "F12") return post({ cmd: "shortcut", command: "devtools" });
      if (key === "Escape") return post({ cmd: "shortcut", command: "overlay-close" });
    }
  };

  window.addEventListener("keydown", event => {
    event.preventDefault = () => {
      // Only prevent default for Francium-handled combos
      const key = event.key.toLowerCase();
      const control = event.ctrlKey;
      const shift = event.shiftKey;
      const alt = event.altKey;
      if (alt && !control && (key === "arrowleft" || key === "arrowright")) {
        event.preventDefault();
      }
      if (control && !alt && !shift) {
        const valid = ["t","w","l","k","tab","r","f","p","=","+","-","0"];
        if (valid.includes(key)) {
          event.preventDefault();
        }
      }
      if (!control && !alt && !shift && ["F5","F11","F12","Escape"].includes(key)) {
        event.preventDefault();
      }
    }();
    shortcut(event);
  });
})();