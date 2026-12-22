(() => {
  const post = message => window.ipc.postMessage(JSON.stringify(message));
  const address = document.getElementById("address");
  const tabs = document.getElementById("tabs");
  const settingsButton = document.getElementById("settings");
  const bookmarkButton = document.getElementById("bookmark");
  const libraryButton = document.getElementById("library");
  const readerButton = document.getElementById("reader");
  const focusButton = document.getElementById("focus-toggle");
  const shield = document.getElementById("shield");
  const shieldCount = document.getElementById("shield-count");
  const shieldPopover = document.getElementById("shield-popover");
  const shieldTrackers = document.getElementById("shield-trackers");
  const shieldAds = document.getElementById("shield-ads");
  const shieldBanners = document.getElementById("shield-banners");
  const shieldStatus = document.getElementById("shield-status");
  const shieldStatusDot = document.getElementById("shield-status-dot");
  const shieldSettings = document.getElementById("shield-settings");
  const findbar = document.getElementById("findbar");
  const findInput = document.getElementById("find-input");
  const findCount = document.getElementById("find-count");
  const zoomChip = document.getElementById("zoom-chip");
  const downloadsPanel = document.getElementById("downloads-panel");
  const downloadList = document.getElementById("download-list");
  let zoomTimer = 0;
  let latestState = null;

  const applyTheme = () => {
    document.documentElement.dataset.theme =
      window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  };
  applyTheme();
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", applyTheme);

  const closeShield = () => {
    shieldPopover.hidden = true;
    shield.setAttribute("aria-expanded", "false");
  };
  const updateShield = (stats, active) => {
    const trackers = stats?.trackers || 0;
    const ads = stats?.ads || 0;
    const banners = stats?.banners || 0;
    const total = trackers + ads + banners;
    shieldTrackers.textContent = trackers;
    shieldAds.textContent = ads;
    shieldBanners.textContent = banners;
    shieldCount.textContent = total;
    shieldCount.hidden = total === 0;
    shieldStatus.textContent = active ? "Active" : "Paused";
    shieldStatusDot.classList.toggle("paused", !active);
  };
  shield.onclick = () => {
    const open = shieldPopover.hidden;
    shieldPopover.hidden = !open;
    shield.setAttribute("aria-expanded", String(open));
  };
  shieldSettings.onclick = () => {
    closeShield();
    post({ cmd: "overlay-open" });
    post({ cmd: "settings" });
  };
  document.addEventListener("pointerdown", event => {
    if (!shield.contains(event.target) && !shieldPopover.contains(event.target)) {
      closeShield();
    }
  });

  window.updateState = state => {
    latestState = state;
    const compactMode = Boolean(state.compact_mode);
    document.body.classList.toggle("compact-mode", compactMode);
    document.body.classList.toggle("focus-mode", Boolean(state.focus_mode));
    if (compactMode) {
      closeShield();
    }
    updateShield(state.privacy, state.shield_active);
    downloadList.replaceChildren();
    for (const download of state.downloads || []) {
      const row = document.createElement("div");
      row.className = "download-row";
      const name = document.createElement("strong");
      name.textContent = download.filename;
      const source = document.createElement("span");
      source.textContent = download.url;
      const status = document.createElement("span");
      status.textContent = download.status;
      row.append(name, source, status);
      downloadList.append(row);
    }
    tabs.replaceChildren();
    const workspaceTabs = state.tabs.filter(tab => tab.workspace === state.active_workspace);
    let displayedTabs = state.focus_mode
      ? workspaceTabs.filter(tab => tab.id === state.active)
      : workspaceTabs.slice(0, 100);
    if (!state.focus_mode && !displayedTabs.some(tab => tab.id === state.active)) {
      const activeTab = workspaceTabs.find(tab => tab.id === state.active);
      if (activeTab) displayedTabs = displayedTabs.slice(0, 99).concat(activeTab);
    }
    for (const tab of displayedTabs) {
      const item = document.createElement("div");
      item.className = "tab" + (tab.id === state.active ? " active" : "") +
        (tab.hibernated ? " hibernated" : "") + (tab.dimmed ? " dimmed" : "");
      if (tab.hibernated) item.title = `${tab.title || "New tab"} · Hibernated`;
      else if (tab.group) item.title = `${tab.title || "New tab"} · ${tab.group}`;
      item.setAttribute("role", "tab");
      item.setAttribute("aria-selected", tab.id === state.active ? "true" : "false");
      item.oncontextmenu = event => {
        event.preventDefault();
        post({ cmd: "tab-menu", id: tab.id });
      };

      if (tab.favicon) {
        const favicon = document.createElement("img");
        favicon.className = "favicon";
        favicon.src = tab.favicon;
        favicon.alt = "";
        favicon.onerror = () => {
          const fallback = document.createElement("span");
          fallback.className = "favicon-fallback";
          favicon.replaceWith(fallback);
        };
        item.append(favicon);
      } else {
        const fallback = document.createElement("span");
        fallback.className = "favicon-fallback";
        item.append(fallback);
      }

      const title = document.createElement("button");
      title.className = "tab-title";
      title.textContent = tab.title || "New tab";
      title.title = tab.title || "New tab";
      title.onclick = () => post({ cmd: "switch", id: tab.id });

      const close = document.createElement("button");
      close.className = "close";
      close.textContent = "×";
      close.title = "Close tab";
      close.onclick = event => {
        event.stopPropagation();
        post({ cmd: "close", id: tab.id });
      };
      item.append(title, close);
      tabs.append(item);
    }
    const add = document.createElement("button");
    add.id = "add";
    add.textContent = "+";
    add.title = "New tab";
    add.onclick = () => post({ cmd: "new" });
    tabs.append(add);
    const sidebar = document.createElement("button");
    sidebar.id = "sidebar-toggle";
    sidebar.className = "tab-action";
    sidebar.title = "Vertical tabs and workspaces";
    sidebar.setAttribute("aria-label", sidebar.title);
    sidebar.setAttribute("aria-pressed", String(Boolean(state.sidebar_pinned)));
    sidebar.innerHTML = "<svg aria-hidden=\"true\" viewBox=\"0 0 18 18\"><path d=\"M3 3.5h12v11H3zM7 3.5v11M9.5 6h3M9.5 9h3M9.5 12h2\"/></svg>";
    sidebar.onclick = () => {
      post({ cmd: "overlay-open" });
      post({ cmd: "sidebar-toggle" });
    };
    tabs.append(sidebar);
    bookmarkButton.setAttribute("aria-pressed", String(Boolean(state.bookmark_active)));
    readerButton.setAttribute("aria-pressed", String(Boolean(state.reader_mode)));
    focusButton.setAttribute("aria-pressed", String(Boolean(state.focus_mode)));
    if (document.activeElement !== address) address.value = state.url || "";
  };

  document.getElementById("back").onclick = () => post({ cmd: "back" });
  document.getElementById("forward").onclick = () => post({ cmd: "forward" });
  document.getElementById("reload").onclick = () => post({ cmd: "reload" });
  document.getElementById("home").onclick = () => post({ cmd: "home" });
  settingsButton.onclick = () => {
    closeShield();
    post({ cmd: "overlay-open" });
    post({ cmd: "settings" });
  };
  bookmarkButton.onclick = () => post({ cmd: "bookmark-toggle" });
  libraryButton.onclick = () => {
    post({ cmd: "overlay-open" });
    post({ cmd: "library-open" });
  };
  readerButton.onclick = () => post({ cmd: "reader-toggle" });
  focusButton.onclick = () => post({ cmd: "focus-toggle" });
  document.getElementById("devtools").onclick = () => post({ cmd: "devtools" });
  document.getElementById("downloads").onclick = () => {
    downloadsPanel.hidden = !downloadsPanel.hidden;
  };
  document.getElementById("downloads-close").onclick = () => {
    downloadsPanel.hidden = true;
  };

  const closeFind = () => {
    findbar.hidden = true;
    findCount.textContent = "";
    post({ cmd: "find-close" });
  };
  const runFind = backward => {
    const query = findInput.value;
    if (!query) return;
    post({ cmd: "find", value: query, backward });
  };
  window.openFindBar = () => {
    findbar.hidden = false;
    post({ cmd: "find-open" });
    findInput.focus();
    findInput.select();
  };
  window.showZoom = zoom => {
    clearTimeout(zoomTimer);
    zoomChip.textContent = `${Math.round(zoom * 100)}%`;
    zoomChip.hidden = false;
    zoomTimer = setTimeout(() => { zoomChip.hidden = true; }, 2000);
  };
  findInput.addEventListener("keydown", event => {
    if (event.key === "Enter") {
      event.preventDefault();
      runFind(event.shiftKey);
    } else if (event.key === "Escape") {
      event.preventDefault();
      closeFind();
    }
  });
  document.getElementById("find-prev").onclick = () => runFind(true);
  document.getElementById("find-next").onclick = () => runFind(false);
  document.getElementById("find-close").onclick = closeFind;

  address.addEventListener("keydown", event => {
    if (event.key === "Enter") {
      post({ cmd: "navigate", value: address.value });
      address.blur();
    }
  });
  address.addEventListener("focus", () => { address.readOnly = false; });
  address.addEventListener("blur", () => {
    address.readOnly = true;
    if (latestState) address.value = latestState.url || "";
  });

  window.addEventListener("keydown", event => {
    const key = event.key.toLowerCase();
    if (event.ctrlKey && key === "t") { event.preventDefault(); post({ cmd: "new" }); }
    else if (event.ctrlKey && key === "w") { event.preventDefault(); post({ cmd: "close-active" }); }
    else if (event.ctrlKey && event.shiftKey && key === "t") { event.preventDefault(); post({ cmd: "undo-close" }); }
    else if (event.ctrlKey && key === "l") { event.preventDefault(); address.focus(); address.select(); }
    else if (event.ctrlKey && event.key === "tab") { event.preventDefault(); post({ cmd: "next" }); }
    else if (event.ctrlKey && key === "f") { event.preventDefault(); window.openFindBar(); }
    else if (event.ctrlKey && key === "p") { event.preventDefault(); post({ cmd: "print" }); }
    else if (event.ctrlKey && (key === "+" || key === "=")) { event.preventDefault(); post({ cmd: "zoom-in" }); }
    else if (event.ctrlKey && key === "-") { event.preventDefault(); post({ cmd: "zoom-out" }); }
    else if (event.ctrlKey && key === "0") { event.preventDefault(); post({ cmd: "zoom-reset" }); }
    else if (event.ctrlKey && event.shiftKey && key === "r") { event.preventDefault(); post({ cmd: "reader-toggle" }); }
    else if (event.ctrlKey && key === "r") { event.preventDefault(); post({ cmd: "reload" }); }
    else if (event.altKey && event.key === "arrowleft") { event.preventDefault(); post({ cmd: "back" }); }
    else if (event.altKey && event.key === "arrowright") { event.preventDefault(); post({ cmd: "forward" }); }
    else if (event.key === "F5") { event.preventDefault(); post({ cmd: "reload" }); }
    else if (event.key === "F12") { event.preventDefault(); post({ cmd: "devtools" }); }
  });
})();
