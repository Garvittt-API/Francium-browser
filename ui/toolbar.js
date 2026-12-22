(() => {
  window.ipc.postMessage(JSON.stringify({ cmd:"ui-toolbar-start" }));
  const post = message => {
    window.ipc.postMessage(JSON.stringify(message));
    window.ipc.postMessage(JSON.stringify({ cmd:"ui-click", control:message.cmd }));
  };
  const address = document.getElementById("address");
  const tabs = document.getElementById("tabs");
  const settingsButton = document.getElementById("settings");
  const sidebarButton = document.getElementById("sidebar-toggle");
  const moreButton = document.getElementById("more");
  const moreMenu = document.getElementById("more-menu");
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
    if (open) {
      post({ cmd:"overlay-open" });
      post({ cmd:"shield-open" });
    } else {
      post({ cmd:"panel-close" });
    }
  };
  shieldSettings.onclick = () => {
    closeShield();
    post({ cmd: "overlay-open" });
    post({ cmd: "settings" });
  };
  document.addEventListener("pointerdown", event => {
    if (!shield.contains(event.target) && !shieldPopover.contains(event.target)) {
      const wasOpen = !shieldPopover.hidden;
      closeShield();
      if (wasOpen) post({ cmd:"panel-close" });
    }
  });

  window.updateState = state => {
    latestState = state;
    const compactMode = Boolean(state.compact_mode);
    document.body.classList.toggle("compact-mode", compactMode);
    document.body.classList.toggle("focus-mode", Boolean(state.focus_mode));
    document.body.classList.toggle("vertical-tabs", Boolean(state.vertical_tabs));
    document.body.classList.toggle("overlay-open", Boolean(state.overlay_open));
    if (compactMode) {
      closeShield();
    }
    updateShield(state.privacy, state.shield_active);
    document.getElementById("back").disabled = !state.can_back;
    document.getElementById("forward").disabled = !state.can_forward;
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
      item.dataset.tooltip = tab.hibernated
        ? `${tab.title || "New tab"} · Hibernated`
        : tab.group ? `${tab.title || "New tab"} · ${tab.group}` : "";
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
      title.dataset.tooltip = tab.title || "New tab";
      title.onclick = () => post({ cmd: "switch", id: tab.id });

      const close = document.createElement("button");
      close.className = "close";
      close.textContent = "×";
      close.dataset.tooltip = "Close tab";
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
    add.dataset.tooltip = "New tab";
    add.onclick = () => post({ cmd: "new" });
    tabs.append(add);
    sidebarButton.setAttribute("aria-pressed", String(Boolean(state.sidebar_pinned)));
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
  sidebarButton.onclick = () => {
    post({ cmd: "overlay-open" });
    post({ cmd: "sidebar-toggle" });
  };
  moreButton.onclick = () => {
    post({ cmd:"more" });
  };
  moreMenu.addEventListener("click", event => {
    const button = event.target.closest("button[data-command]");
    if (!button) return;
    moreMenu.hidden = true;
    moreButton.setAttribute("aria-expanded", "false");
    const command = button.dataset.command;
    if (command === "sidebar-toggle") post({ cmd: "overlay-open" });
    if (command === "library-open") post({ cmd: "overlay-open" });
    post({ cmd: command });
  });
  document.addEventListener("pointerdown", event => {
    if (!moreButton.contains(event.target) && !moreMenu.contains(event.target)) {
      const wasOpen = !moreMenu.hidden;
      moreMenu.hidden = true;
      moreButton.setAttribute("aria-expanded", "false");
      if (wasOpen) post({ cmd:"panel-close" });
    }
  });
  window.updateMore = open => {
    moreMenu.hidden = !open;
    moreButton.setAttribute("aria-expanded", String(open));
  };
  document.getElementById("downloads").onclick = () => {
    post({ cmd: "overlay-open" });
    post({ cmd: "downloads-open" });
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
    if (event.key === "Escape") {
      if (!shieldPopover.hidden) {
        closeShield();
        post({ cmd:"panel-close" });
      } else if (!moreMenu.hidden) {
        moreMenu.hidden = true;
        moreButton.setAttribute("aria-expanded", "false");
        post({ cmd:"panel-close" });
      }
    } else if (event.ctrlKey && key === "t") { event.preventDefault(); post({ cmd: "new" }); }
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
