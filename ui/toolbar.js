(() => {
  const $ = id => document.getElementById(id);
  const raw = message => window.ipc?.postMessage(JSON.stringify(message));
  // `emit` is for keyboard and programmatic messages; `send` also records the click.
  const emit = (cmd, extra) => raw({ cmd, ...extra });
  const send = (cmd, extra) => {
    emit(cmd, extra);
    const detail = cmd === "set-setting" ? `:${extra.key}=${extra.value}` : "";
    raw({ cmd: "ui-log", message: `click:${cmd}${detail}` });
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

  const address = $("address");
  const tabStrip = $("tabs");
  const findbar = $("findbar");
  const findInput = $("find-input");
  const tooltip = $("tooltip");
  const notice = $("notice");
  const tabNodes = new Map();
  let state = null;
  let zoomTimer = 0;
  let noticeTimer = 0;
  let tipTimer = 0;
  let tipTarget = null;

  const francium = window.francium = {
    emit, send, el, icon, favicon,
    state: () => state,
    menuPoint: { x: 12, y: 40 }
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
    const viewport = document.documentElement;
    // Pages cover the chrome's surroundings, so a tip has to stay inside it.
    const inSidebar = state?.layout === "sidebar" && !state.panel && target.closest("#sidebar");
    let left = Math.max(2, Math.min((inSidebar ? 296 : viewport.clientWidth) - size.width - 2,
      anchor.left + (anchor.width - size.width) / 2));
    let top = anchor.bottom + 4;
    if (state?.layout === "rail" && !state.panel && target.closest("#bar")) {
      // The floating bar has no room above or below: sit beside the control.
      left = Math.max(2, anchor.left - size.width - 6);
      top = anchor.top + (anchor.height - size.height) / 2;
    } else if (top + size.height > (inSidebar || state?.panel ? viewport.clientHeight : state?.find_open ? 116 : 72) - 2) {
      top = anchor.top - size.height - 4;
    }
    tooltip.style.left = `${left}px`;
    tooltip.style.top = `${Math.max(2, top)}px`;
    tooltip.classList.toggle("rail-tip", Boolean(target.closest("#rail")));
    tooltip.classList.add("visible");
  };
  document.addEventListener("pointerover", event => {
    const target = event.target.closest?.("[data-tip]");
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

  // ---- Tab strip ----------------------------------------------------------
  const createTabNode = id => {
    const item = el("div", "tab");
    item.setAttribute("role", "tab");
    const slot = el("span", "fav-slot");
    const title = el("button", "tab-title");
    const close = el("button", "tab-close");
    close.append(icon("close"));
    close.dataset.tip = "Close tab · Ctrl+W";
    close.setAttribute("aria-label", "Close tab");
    item.append(slot, title, close);
    item.addEventListener("click", event => {
      send(event.target.closest(".tab-close") ? "close" : "switch", { id });
    });
    item.addEventListener("auxclick", event => {
      if (event.button === 1) send("close", { id });
    });
    item.addEventListener("contextmenu", event => {
      event.preventDefault();
      francium.menuPoint = { x: event.clientX, y: event.clientY };
      send("tab-menu", { id });
    });
    return { item, slot, title, favicon: null };
  };

  const renderTabs = next => {
    let visible = next.tabs.filter(tab => tab.workspace === next.active_workspace);
    if (next.compact_mode) visible = visible.filter(tab => tab.id === next.active);
    if (visible.length > 100) {
      const active = visible.find(tab => tab.id === next.active);
      visible = visible.slice(0, 99);
      if (active && !visible.includes(active)) visible.push(active);
    }
    const wanted = new Set(visible.map(tab => tab.id));
    for (const [id, node] of tabNodes) {
      if (!wanted.has(id)) {
        node.item.remove();
        tabNodes.delete(id);
      }
    }
    visible.forEach((tab, index) => {
      let node = tabNodes.get(tab.id);
      if (!node) {
        node = createTabNode(tab.id);
        tabNodes.set(tab.id, node);
      }
      const label = tab.title || "New tab";
      node.item.classList.toggle("active", tab.id === next.active);
      node.item.classList.toggle("hibernated", tab.hibernated);
      node.item.classList.toggle("dimmed", tab.dimmed);
      node.item.setAttribute("aria-selected", String(tab.id === next.active));
      if (node.favicon !== tab.favicon) {
        node.favicon = tab.favicon;
        node.slot.replaceChildren(favicon(tab));
      }
      node.title.textContent = label;
      node.title.dataset.tip = tab.hibernated ? `${label} · Hibernated`
        : tab.group ? `${label} · ${tab.group}` : label;
      if (tabStrip.children[index] !== node.item) {
        tabStrip.insertBefore(node.item, tabStrip.children[index] || null);
      }
    });
  };

  // ---- Popovers -----------------------------------------------------------
  const placePopover = (popover, anchorId) => {
    if (popover.hidden) return;
    const anchor = $(anchorId).getBoundingClientRect();
    // Sidebar and compact states can hide the anchor, which then measures zero.
    const right = anchor.width ? document.documentElement.clientWidth - anchor.right : 8;
    popover.style.left = "auto";
    popover.style.right = `${Math.max(8, right - 4)}px`;
    popover.style.top = `${anchor.width ? anchor.bottom + 8 : 70}px`;
  };

  const renderShield = next => {
    const trackers = next.privacy?.trackers || 0;
    const ads = next.privacy?.ads || 0;
    const banners = next.privacy?.banners || 0;
    const total = trackers + ads + banners;
    $("shield-trackers").textContent = trackers;
    $("shield-ads").textContent = ads;
    $("shield-banners").textContent = banners;
    for (const id of ["shield-count", "rail-count"]) {
      $(id).textContent = total > 99 ? "99+" : total;
      $(id).hidden = total === 0;
    }
    const sitePaused = Boolean(next.site_paused);
    $("shield-status").textContent = sitePaused ? "Paused on this site"
      : next.shield_active ? "Active" : "Paused";
    $("shield-status-dot").classList.toggle("paused", sitePaused || !next.shield_active);
    const toggle = $("shield-exception");
    toggle.setAttribute("aria-checked", String(sitePaused));
    toggle.disabled = !next.site_origin;
    $("shield-site").textContent = next.site_origin
      ? `${new URL(next.site_origin).host} (reload to apply)` : "Open a website first";
    for (const id of ["shield", "rail-shield"]) {
      $(id).classList.toggle("site-paused", sitePaused);
      $(id).dataset.tip = sitePaused ? "Paused on this site"
        : id === "shield" ? "Privacy shield" : "Shield";
    }
  };

  window.updateState = next => {
    const layoutChanged = !state || state.layout !== next.layout;
    state = next;
    const body = document.body;
    body.classList.toggle("layout-topbar", next.layout === "topbar");
    body.classList.toggle("layout-sidebar", next.layout === "sidebar");
    body.classList.toggle("rail-mode", next.layout === "rail");
    body.classList.toggle("glass", Boolean(next.glass_ui));
    body.classList.toggle("compact-mode", Boolean(next.compact_mode));
    body.classList.toggle("find-open", Boolean(next.find_open));
    body.classList.toggle("overlay-open", Boolean(next.panel));
    if (layoutChanged) hideTip();

    renderTabs(next);
    renderShield(next);
    $("back").disabled = !next.can_back;
    $("forward").disabled = !next.can_forward;
    if (document.activeElement !== address) address.value = next.url || "";

    const panel = next.panel;
    for (const [id, name] of [["shield", "shield"], ["downloads", "downloads"],
      ["more", "more"], ["settings", "settings"]]) {
      $(id).setAttribute("aria-expanded", String(panel === name));
    }
    $("sidebar-toggle").setAttribute("aria-pressed",
      String(panel === "sidebar" || next.layout === "sidebar"));
    for (const [id, name] of [["rail-tabs", "sidebar"], ["rail-shield", "shield"],
      ["rail-downloads", "downloads"],
      ["rail-bookmarks", "bookmarks"], ["rail-settings", "settings"]]) {
      $(id).classList.toggle("current", panel === name);
    }

    const bookmark = $("omni-bookmark");
    bookmark.hidden = next.is_new_tab;
    bookmark.classList.toggle("on", Boolean(next.bookmark_active));
    bookmark.dataset.tip = next.bookmark_active ? "Remove bookmark" : "Bookmark this page";
    bookmark.setAttribute("aria-label", bookmark.dataset.tip);
    const reader = $("omni-reader");
    reader.hidden = next.is_new_tab;
    reader.classList.toggle("on", Boolean(next.reader_mode));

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

    findbar.hidden = !next.find_open;
    $("shield-popover").hidden = panel !== "shield";
    $("more-menu").hidden = panel !== "more";
    placePopover($("shield-popover"), "shield");
    placePopover($("more-menu"), "more");
    window.franciumOverlayRender?.(next);
  };
  window.franciumRender = window.updateState;

  // ---- Buttons ------------------------------------------------------------
  // Every static button that carries data-cmd maps to exactly one IPC command.
  for (const button of document.querySelectorAll("button[data-cmd]")) {
    button.addEventListener("click", () => send(button.dataset.cmd));
  }

  $("shield-exception").addEventListener("click", () => {
    if (state?.site_origin) {
      send("set-site-exception", { origin: state.site_origin, enabled: !state.site_paused });
    }
  });

  // ---- Address, find, zoom, notices --------------------------------------
  address.addEventListener("focus", () => address.select());
  address.addEventListener("keydown", event => {
    if (event.key === "Enter" && address.value.trim()) {
      const value = address.value;
      address.blur();
      emit("navigate", { value });
    } else if (event.key === "Escape") {
      address.value = state?.url || "";
      address.blur();
    }
  });
  window.franciumFocusAddress = () => {
    address.focus();
    address.select();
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
    noticeTimer = setTimeout(() => { notice.hidden = true; }, 3500);
  };

  // ---- Keyboard -----------------------------------------------------------
  const shortcut = event => {
    const key = event.key.toLowerCase();
    const control = event.ctrlKey;
    const shift = event.shiftKey;
    if (event.altKey && !control) {
      if (key === "arrowleft") return "back";
      if (key === "arrowright") return "forward";
      return "";
    }
    if (control && !event.altKey) {
      if (shift) return { t: "undo-close", r: "reader" }[key] || "";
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
    const command = shortcut(event);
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
