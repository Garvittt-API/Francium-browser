(() => {
  const $ = id => document.getElementById(id);
  const raw = message => window.ipc?.postMessage(JSON.stringify(message));
  // `emit` is for keyboard and programmatic messages; `send` also records the click.
  const emit = (cmd, extra) => raw({ cmd, ...extra });
  const send = (cmd, extra) => {
    const detail = cmd === "set-setting" ? `:${extra.key}=${extra.value}` : "";
    // Logged first: closing the window ends the process.
    raw({ cmd: "ui-log", message: `click:${cmd}${detail}` });
    emit(cmd, extra);
  };
  const el = (tag, className, text) => {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  };
  const icon = name => {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
    use.setAttribute("href", `#i-${name}`);
    svg.setAttribute("class", "icon");
    svg.setAttribute("aria-hidden", "true");
    svg.append(use);
    return svg;
  };
  const favicon = tab => {
    const fallback = () => el("span", "fav-dot");
    if (!tab.favicon) return fallback();
    const image = el("img", "favicon");
    image.alt = "";
    image.onerror = () => image.replaceWith(fallback());
    image.src = tab.favicon;
    return image;
  };

  const findbar = $("findbar");
  const findInput = $("find-input");
  const tooltip = $("tooltip");
  const notice = $("notice");
  let state = null;
  let zoomTimer = 0;
  let noticeTimer = 0;
  let tipTimer = 0;
  let tipTarget = null;

  const francium = window.francium = {
    emit, send, el, icon, favicon,
    state: () => state,
    menuPoint: { x: 70, y: 40 }
  };

  // ---- Tooltips -----------------------------------------------------------
  const hideTip = () => {
    clearTimeout(tipTimer);
    tipTarget = null;
    tooltip.classList.remove("visible");
    tooltip.hidden = true;
  };
  const placeTip = target => {
    if (!target.isConnected) return;
    tooltip.textContent = target.dataset.tip;
    tooltip.hidden = false;
    const anchor = target.getBoundingClientRect();
    const size = tooltip.getBoundingClientRect();
    const view = document.documentElement;
    // Without an overlay the shell is clipped to the rail, the window buttons
    // and the find bar, so a tip has to stay inside the part that owns it.
    let left = anchor.left + (anchor.width - size.width) / 2;
    let top = anchor.bottom + 1;
    let minimum = 1;
    let maximum = view.clientWidth - size.width - 1;
    if (target.closest("#rail, #sidebar.docked") && !state?.panel) {
      const rail = state?.pinned ? 318 : 58;
      minimum = 7;
      maximum = rail - size.width - 1;
      if (top + size.height > view.clientHeight - 7) top = anchor.top - size.height - 2;
    } else if (state?.panel && target.closest("#rail")) {
      left = anchor.right + 10;
      top = anchor.top + (anchor.height - size.height) / 2;
    } else if (target.closest("#findbar")) {
      left = anchor.left - size.width - 4;
      top = anchor.top + (anchor.height - size.height) / 2;
    } else if (top + size.height > view.clientHeight - 2) {
      top = anchor.top - size.height - 2;
    }
    tooltip.style.left = `${Math.max(minimum, Math.min(maximum, left))}px`;
    tooltip.style.top = `${Math.max(1, top)}px`;
    tooltip.classList.add("visible");
  };
  document.addEventListener("pointerover", event => {
    let target = event.target.closest?.("[data-tip]");
    if (target?.disabled) target = null;
    if (target === tipTarget) return;
    hideTip();
    if (!target || !target.dataset.tip) return;
    tipTarget = target;
    tipTimer = setTimeout(() => placeTip(target), 300);
  });
  // After a press, stay quiet until the pointer reaches a different control;
  // otherwise the tip comes back on top of the menu that the click opened.
  document.addEventListener("pointerdown", event => {
    hideTip();
    tipTarget = event.target.closest?.("[data-tip]") || null;
  }, true);
  document.documentElement.addEventListener("pointerleave", hideTip);

  // ---- Popovers -----------------------------------------------------------
  // Popovers open beside the rail button that owns them.
  const placePopover = (popover, anchorId) => {
    if (popover.hidden) return;
    const anchor = $(anchorId).getBoundingClientRect();
    const size = popover.getBoundingClientRect();
    const view = document.documentElement;
    popover.style.left = `${anchor.right + 14}px`;
    popover.style.top = `${Math.max(46, Math.min(anchor.top - 8, view.clientHeight - size.height - 8))}px`;
  };

  const renderShield = next => {
    const trackers = next.privacy?.trackers || 0;
    const ads = next.privacy?.ads || 0;
    const banners = next.privacy?.banners || 0;
    const total = trackers + ads + banners;
    $("shield-trackers").textContent = trackers;
    $("shield-ads").textContent = ads;
    $("shield-banners").textContent = banners;
    $("rail-count").textContent = total > 99 ? "99+" : total;
    $("rail-count").hidden = total === 0;
    const sitePaused = Boolean(next.site_paused);
    $("shield-status").textContent = sitePaused ? "Paused on this site"
      : next.shield_active ? "Active" : "Paused";
    $("shield-status-dot").classList.toggle("paused", sitePaused || !next.shield_active);
    const toggle = $("shield-exception");
    toggle.setAttribute("aria-checked", String(sitePaused));
    toggle.disabled = !next.site_origin;
    $("shield-site").textContent = next.site_origin
      ? `${new URL(next.site_origin).host} (reload to apply)` : "Open a website first";
    $("rail-shield").classList.toggle("site-paused", sitePaused);
    $("rail-shield").dataset.tip = sitePaused ? "Paused here" : "Shield";
  };

  window.updateState = next => {
    const changed = !state || state.pinned !== next.pinned || state.panel !== next.panel;
    state = next;
    const body = document.body;
    body.classList.toggle("pinned", Boolean(next.pinned));
    body.classList.toggle("glass", Boolean(next.glass_ui));
    body.classList.toggle("compact-mode", Boolean(next.compact_mode));
    body.classList.toggle("overlay-open", Boolean(next.panel));
    if (changed) hideTip();

    renderShield(next);
    const panel = next.panel;
    for (const [id, open] of [["rail-tabs", panel === "sidebar" || next.pinned],
      ["rail-search", panel === "command"], ["rail-library", panel === "bookmarks"],
      ["rail-downloads", panel === "downloads"], ["rail-shield", panel === "shield"],
      ["rail-more", panel === "more"], ["rail-settings", panel === "settings"],
      ["rail-reader", Boolean(next.reader_mode)]]) {
      $(id).classList.toggle("current", open);
      $(id).setAttribute("aria-pressed", String(open));
    }
    $("rail-reader").disabled = next.is_new_tab;
    $("rail-back").disabled = !next.can_back;
    $("rail-forward").disabled = !next.can_forward;
    $("rail-tab-count").textContent = next.tabs
      .filter(tab => tab.workspace === next.active_workspace).length;
    const maximize = $("win-max");
    maximize.querySelector("use").setAttribute("href", next.maximized ? "#i-win-restore" : "#i-win-max");
    maximize.dataset.tip = next.maximized ? "Restore" : "Maximize";
    maximize.setAttribute("aria-label", maximize.dataset.tip);

    $("more-reopen").disabled = !next.can_reopen;
    $("more-bookmark").disabled = next.is_new_tab;
    $("more-reader").disabled = next.is_new_tab;
    $("more-bookmark").querySelector("span").textContent =
      next.bookmark_active ? "Remove bookmark" : "Bookmark page";
    $("more-reader").querySelector("span").textContent =
      next.reader_mode ? "Exit reader mode" : "Reader mode";
    $("more-split").querySelector("span").textContent =
      next.split ? "Close split view" : "Split view";
    $("more-focus").querySelector("span").textContent =
      next.compact_mode ? "Exit focus mode" : "Focus mode";
    $("more-vertical").querySelector("span").textContent =
      next.settings.vertical_tabs ? "Unpin vertical tabs" : "Pin vertical tabs";

    findbar.hidden = !next.find_open;
    $("shield-popover").hidden = panel !== "shield";
    $("more-menu").hidden = panel !== "more";
    placePopover($("shield-popover"), "rail-shield");
    placePopover($("more-menu"), "rail-more");
    window.franciumOverlayRender?.(next);
  };
  window.franciumRender = window.updateState;

  // ---- Buttons ------------------------------------------------------------
  // Every static button that carries data-cmd maps to exactly one IPC command.
  for (const button of document.querySelectorAll("button[data-cmd]")) {
    button.addEventListener("click", () => send(button.dataset.cmd));
  }

  // The mouse's side buttons over the rail or the strip. Over a page, WebView2
  // handles them itself.
  for (const type of ["mousedown", "mouseup"]) {
    window.addEventListener(type, event => {
      if (event.button !== 3 && event.button !== 4) return;
      event.preventDefault();
      if (type === "mouseup") send(event.button === 3 ? "back" : "forward");
    });
  }

  // The empty parts of the rail and the top strip move the window. Dragging
  // starts only once the pointer moves, so that a double click still arrives to
  // toggle maximize.
  const onBackground = event => event.button === 0 && !event.target.closest("button");
  let dragFrom = null;
  const handles = [$("rail"), $("titlebar")];
  for (const handle of handles) {
    handle.addEventListener("mousedown", event => {
      dragFrom = onBackground(event) ? { x: event.screenX, y: event.screenY } : null;
    });
    handle.addEventListener("dblclick", event => {
      if (onBackground(event)) send("window_toggle_maximize");
    });
  }
  window.addEventListener("mouseup", () => { dragFrom = null; });
  window.addEventListener("mousemove", event => {
    if (!dragFrom || !(event.buttons & 1)) return;
    if (Math.hypot(event.screenX - dragFrom.x, event.screenY - dragFrom.y) < 4) return;
    dragFrom = null;
    send("window_drag");
  });

  $("shield-exception").addEventListener("click", () => {
    if (state?.site_origin) {
      send("set-site-exception", { origin: state.site_origin, enabled: !state.site_paused });
    }
  });

  // ---- Find, zoom, notices ------------------------------------------------
  // The omnibox is built by the overlay script.
  window.franciumFocusAddress = () => {
    const field = $("command-input");
    field?.focus();
    field?.select();
  };

  const runFind = backward => {
    if (findInput.value) emit("find", { value: findInput.value, backward });
  };
  const closeFind = () => {
    findbar.hidden = true;
    send("find-close");
  };
  window.showFindBar = () => {
    findbar.hidden = false;
    findInput.focus();
    findInput.select();
  };
  findInput.addEventListener("keydown", event => {
    if (event.key === "Enter") {
      event.preventDefault();
      runFind(event.shiftKey);
    }
  });
  $("find-prev").addEventListener("click", () => runFind(true));
  $("find-next").addEventListener("click", () => runFind(false));
  $("find-close").addEventListener("click", closeFind);

  window.showZoom = zoom => {
    const text = `${Math.round(zoom * 100)}%`;
    clearTimeout(zoomTimer);
    $("zoom-chip").textContent = text;
    $("zoom-chip").hidden = false;
    zoomTimer = setTimeout(() => {
      $("zoom-chip").hidden = true;
    }, 2000);
  };
  window.showNotice = text => {
    clearTimeout(noticeTimer);
    notice.textContent = text;
    notice.hidden = false;
    noticeTimer = setTimeout(() => {
      notice.hidden = true;
      if (state?.panel === "notice") emit("overlay-close");
    }, 3500);
  };

  // ---- Keyboard -----------------------------------------------------------
  const shortcut = event => {
    const key = event.key.toLowerCase();
    const control = event.ctrlKey;
    const shift = event.shiftKey;
    if (event.altKey && !control) {
      if (key === "d") return "focus";
      if (key === "arrowleft") return "back";
      if (key === "arrowright") return "forward";
      return "";
    }
    if (control && !event.altKey) {
      if (shift) return { t: "undo-close", r: "reader", a: "search-tabs" }[key] || "";
      return {
        t: "new", w: "close-active", l: "focus", k: "search-tabs", r: "reload",
        f: "find-open", p: "print", tab: "next", "=": "zoom-in", "+": "zoom-in",
        "-": "zoom-out", "0": "zoom-reset"
      }[key] || "";
    }
    return { f5: "reload", f11: "focus-mode", f12: "devtools" }[key] || "";
  };
  window.addEventListener("keydown", event => {
    if (event.key === "Escape") {
      hideTip();
      if (state?.panel) {
        event.preventDefault();
        emit("overlay-close");
      } else if (state?.find_open) {
        event.preventDefault();
        closeFind();
      }
      return;
    }
    let command = shortcut(event);
    // Backspace navigates only when no panel is open and nothing is being typed.
    if (event.key === "Backspace" && !event.ctrlKey && !event.altKey && !state?.panel
      && !event.target.closest?.("input, textarea, select, [contenteditable]")) {
      command = event.shiftKey ? "forward" : "back";
    }
    if (!command) return;
    event.preventDefault();
    emit(command);
  });
  window.addEventListener("contextmenu", event => {
    if (!event.target.closest("input")) event.preventDefault();
  });

  const ready = () => emit("ui-ready");
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", ready, { once: true });
  } else {
    ready();
  }
})();
