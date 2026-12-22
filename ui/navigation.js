(() => {
  if (window.__franciumNavigationLoaded) return;
  window.__franciumNavigationLoaded = true;

  const post = message => window.ipc?.postMessage(JSON.stringify(message));
  const shortcut = event => {
    const key = event.key.toLowerCase();
    const control = event.ctrlKey;
    const shift = event.shiftKey;
    const alt = event.altKey;
    let command = "";
    if (control && !alt && !shift && key === "t") command = "new";
    else if (control && !alt && !shift && key === "w") command = "close-active";
    else if (control && !alt && !shift && key === "l") command = "focus";
    else if (alt && !control && !shift && key === "d") command = "focus";
    else if (control && !alt && shift && key === "a") command = "search-tabs";
    else if (control && !alt && !shift && key === "k") command = "search-tabs";
    else if (control && !alt && !shift && key === "tab") command = "next";
    else if (control && !alt && !shift && key === "r") command = "reload";
    else if (control && !alt && shift && key === "t") command = "undo-close";
    else if (control && !alt && shift && key === "r") command = "reader-toggle";
    else if (control && !alt && key === "+") command = "zoom-in";
    else if (control && !alt && key === "-") command = "zoom-out";
    else if (control && !alt && key === "0") command = "zoom-reset";
    else if (control && !alt && key === "p") command = "print";
    else if (control && !alt && key === "f") command = "find";
    else if (!control && !alt && !shift && event.key === "F5") command = "reload";
    else if (!control && !alt && !shift && event.key === "F11") command = "focus-mode";
    else if (!control && !alt && !shift && event.key === "F12") command = "devtools";
    else if (alt && !control && !shift && event.key === "ArrowLeft") command = "back";
    else if (alt && !control && !shift && event.key === "ArrowRight") command = "forward";
    if (!command) return;
    event.preventDefault();
    post({ cmd: "shortcut", command });
  };
  window.addEventListener("keydown", shortcut, true);

  // Backspace goes back only when nothing is being typed and the page has not
  // used the key itself, so this listens after the page has had its turn.
  window.addEventListener("keydown", event => {
    if (event.key !== "Backspace" || event.defaultPrevented || !event.isTrusted
      || event.ctrlKey || event.altKey || event.metaKey) return;
    const target = event.composedPath()[0];
    if (document.designMode === "on" || target?.isContentEditable
      || /^(INPUT|TEXTAREA|SELECT)$/.test(target?.nodeName)) return;
    event.preventDefault();
    post({ cmd: "shortcut", command: event.shiftKey ? "forward" : "back" });
  });

  const openUrl = url => {
    if (url) post({ cmd: "navigate-new-tab", value: url });
  };
  const originalOpen = window.open;
  window.open = function(url) {
    if (url) {
      openUrl(String(url));
      return null;
    }
    return originalOpen.apply(this, arguments);
  };
  document.addEventListener("click", event => {
    const anchor = event.target.closest?.("a[target='_blank']");
    if (!anchor || !anchor.href) return;
    event.preventDefault();
    openUrl(anchor.href);
  }, true);
})();
