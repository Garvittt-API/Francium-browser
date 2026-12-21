(() => {
  const post = message => window.ipc.postMessage(JSON.stringify(message));
  const address = document.getElementById("address");
  const tabs = document.getElementById("tabs");
  const settingsButton = document.getElementById("settings");
  const shield = document.getElementById("shield");
  const shieldCount = document.getElementById("shield-count");
  const shieldPopover = document.getElementById("shield-popover");
  const shieldTrackers = document.getElementById("shield-trackers");
  const shieldAds = document.getElementById("shield-ads");
  const shieldBanners = document.getElementById("shield-banners");
  const shieldStatus = document.getElementById("shield-status");
  const shieldStatusDot = document.getElementById("shield-status-dot");
  const shieldSettings = document.getElementById("shield-settings");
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
    if (compactMode) {
      closeShield();
    }
    updateShield(state.privacy, state.shield_active);
    tabs.replaceChildren();
    for (const tab of state.tabs) {
      const item = document.createElement("div");
      item.className = "tab" + (tab.id === state.active ? " active" : "") +
        (tab.hibernated ? " hibernated" : "");
      if (tab.hibernated) item.title = "Hibernated tab";
      item.setAttribute("role", "tab");
      item.setAttribute("aria-selected", tab.id === state.active ? "true" : "false");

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
    if (document.activeElement !== address) address.value = state.url || "";
  };

  document.getElementById("back").onclick = () => post({ cmd: "back" });
  document.getElementById("forward").onclick = () => post({ cmd: "forward" });
  document.getElementById("reload").onclick = () => post({ cmd: "reload" });
  document.getElementById("home").onclick = () => post({ cmd: "home" });
  settingsButton.onclick = () => {
    closeShield();
    post({ cmd: "settings" });
  };
  document.getElementById("devtools").onclick = () => post({ cmd: "devtools" });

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
    else if (event.ctrlKey && key === "l") { event.preventDefault(); address.focus(); address.select(); }
    else if (event.ctrlKey && event.key === "tab") { event.preventDefault(); post({ cmd: "next" }); }
    else if (event.ctrlKey && key === "r") { event.preventDefault(); post({ cmd: "reload" }); }
    else if (event.altKey && event.key === "arrowleft") { event.preventDefault(); post({ cmd: "back" }); }
    else if (event.altKey && event.key === "arrowright") { event.preventDefault(); post({ cmd: "forward" }); }
    else if (event.key === "F5") { event.preventDefault(); post({ cmd: "reload" }); }
    else if (event.key === "F12") { event.preventDefault(); post({ cmd: "devtools" }); }
  });
})();
