(() => {
  window.ipc?.postMessage(JSON.stringify({ cmd:"ui-overlay-start" }));
  if (window.__franciumOverlayLoaded) return;
  window.__franciumOverlayLoaded = true;

  const start = () => {
    if (!document.body || document.getElementById("__francium-browser-ui")) return;
    const host = document.createElement("div");
    host.id = "__francium-browser-ui";
    host.style.cssText = "position:fixed;inset:0;z-index:1;pointer-events:none";
    const root = host.attachShadow({ mode: "closed" });
    root.innerHTML = `
      <style>
        :host{font:13px "Segoe UI",system-ui,sans-serif;color-scheme:light dark}
        *{box-sizing:border-box}
        button,input,select{font:inherit;color:inherit}
        button{cursor:pointer}
        [data-tooltip]{position:relative}
        [data-tooltip]:hover:after,[data-tooltip]:focus-visible:after{
          position:absolute;left:50%;top:calc(100% + 6px);z-index:20;
          content:attr(data-tooltip);transform:translate(-50%,0);padding:5px 8px;
          border-radius:7px;background:#24262b;color:#fff;box-shadow:0 8px 24px rgba(0,0,0,.25);
          font-size:11.5px;white-space:nowrap;pointer-events:none}
        button:focus-visible,input:focus-visible,select:focus-visible{outline:2px solid #ff5a36;outline-offset:2px}
        #edge{position:fixed;inset:72px auto 0 0;width:7px;pointer-events:auto}
        #scrim{position:fixed;inset:72px 0 0;display:none;pointer-events:auto;z-index:1;
          background:rgba(8,9,12,.55);backdrop-filter:blur(4px)}
        :host([data-open="true"]) #scrim{display:block}
        #drawer{position:fixed;inset:72px auto 0 0;width:284px;display:flex;flex-direction:column;
          color:#1a1d24;background:rgba(250,250,252,.97);border-right:1px solid #dfe1e6;
          box-shadow:8px 0 28px rgba(0,0,0,.16);transform:translateX(-101%);
          transition:transform 150ms ease;pointer-events:auto;z-index:2}
        :host([data-dark="true"]) #drawer{color:#eceef2;background:rgba(30,31,35,.97);
          border-color:rgba(255,255,255,.09);box-shadow:8px 0 28px rgba(0,0,0,.42)}
        :host([data-open="true"]) #drawer,:host([data-hover="true"]) #drawer{transform:translateX(0)}
        :host([data-focus="true"]) #drawer{transform:translateX(-101%)}
        :host([data-compact="true"]) #drawer,:host([data-compact="true"]) #edge{visibility:hidden}
        #edge:hover{width:12px}
        .head{display:grid;grid-template-columns:1fr auto auto;gap:6px;align-items:center;padding:12px;
          border-bottom:1px solid #e8e9ed}
        :host([data-dark="true"]) .head,:host([data-dark="true"]) .toolbar{border-color:rgba(255,255,255,.08)}
        .brand{font-weight:600;font-size:13px}
        .icon{width:30px;height:30px;border:0;border-radius:8px;background:transparent;display:grid;place-items:center}
        .icon:hover,.action:hover,.tab:hover,.entry:hover{background:rgba(90,100,120,.1)}
        :host([data-dark="true"]) .icon:hover,:host([data-dark="true"]) .action:hover,
        :host([data-dark="true"]) .tab:hover,:host([data-dark="true"]) .entry:hover{background:rgba(255,255,255,.08)}
        .icon svg{width:16px;height:16px;fill:none;stroke:currentColor;stroke-width:1.7;
          stroke-linecap:round;stroke-linejoin:round}
        .workspace{display:flex;gap:6px;padding:10px 12px}
        select,input{min-width:0;height:32px;padding:0 9px;border:1px solid #dfe1e6;border-radius:8px;
          background:#fff;color:inherit}
        :host([data-dark="true"]) select,:host([data-dark="true"]) input{
          background:#292b31;border-color:rgba(255,255,255,.12)}
        select{flex:1}
        .workspace button,.action{height:32px;padding:0 9px;border:1px solid #dfe1e6;
          border-radius:8px;background:transparent}
        .workspace-name{flex:1}
        :host([data-dark="true"]) .workspace button,:host([data-dark="true"]) .action{
          border-color:rgba(255,255,255,.12)}
        .search{margin:0 12px 8px;width:calc(100% - 24px)}
        .toolbar{display:flex;gap:6px;padding:0 12px 9px;border-bottom:1px solid #e8e9ed}
        .toolbar .action{flex:1}
        #tabs,#entries{flex:1;min-height:0;overflow:auto;padding:4px 8px}
        .tab,.entry{display:flex;align-items:center;gap:8px;min-height:38px;padding:4px 6px;
          border-radius:8px}
        .tab.active{background:rgba(255,90,54,.12)}
        .tab.dim{opacity:.55}
        .fav{width:17px;height:17px;flex:0 0 17px;object-fit:contain;border-radius:4px}
        .fallback{width:8px;height:8px;margin:0 4px;border-radius:50%;background:#999}
        .name{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
        .hint{font-size:10px;opacity:.65}
        .small{width:24px;height:24px;border:0;border-radius:6px;background:transparent}
        .foot{padding:9px 12px;border-top:1px solid #e8e9ed;color:#6b7280;font-size:11px}
        :host([data-dark="true"]) .foot{border-color:rgba(255,255,255,.08);color:#9aa0ab}
        #library{display:none;flex:1;min-height:0;flex-direction:column}
        :host([data-mode="library"]) #tabs,:host([data-mode="context"]) #tabs,
        :host([data-mode="library"]) #workspace,:host([data-mode="context"]) #workspace,
        :host([data-mode="library"]) #tab-actions,:host([data-mode="context"]) #tab-actions{display:none}
        :host([data-mode="library"]) #library{display:flex}
        .switcher{display:flex;gap:6px;padding:10px 12px 8px}
        .switcher button{flex:1;height:30px;border:0;border-radius:7px;background:transparent}
        .switcher button[aria-pressed="true"]{background:rgba(90,100,120,.12);font-weight:600}
        :host([data-dark="true"]) .switcher button[aria-pressed="true"]{background:rgba(255,255,255,.1)}
        #context{display:none;position:absolute;left:14px;top:82px;width:250px;padding:7px;
          border:1px solid #dfe1e6;border-radius:10px;background:#fff;box-shadow:0 12px 32px rgba(0,0,0,.2)}
        :host([data-mode="context"]) #context{display:grid}
        :host([data-dark="true"]) #context{background:#24262b;border-color:rgba(255,255,255,.12)}
        #context button{height:34px;padding:0 9px;text-align:left;border:0;border-radius:6px;background:transparent}
        #context button:hover{background:rgba(90,100,120,.1)}
        #group-entry{display:flex;gap:6px;padding:5px}
        #group-entry[hidden]{display:none}
        #group-entry input{flex:1;width:0}
        #group-entry button{border:0;background:#ff5a36;color:#fff;padding:0 9px}
        .tagline{padding:0 12px 8px;color:#6b7280;font-size:11px}
        :host([data-dark="true"]) .tagline{color:#9aa0ab}
        .splitter{position:fixed;top:0;bottom:0;width:7px;z-index:2;display:none;
          cursor:col-resize;pointer-events:auto;background:rgba(255,90,54,.5)}
        :host([data-split="left"]) .splitter,:host([data-split="right"]) .splitter{display:block}
        :host([data-split="left"]) .splitter{right:0}
        :host([data-split="right"]) .splitter{left:0}
        .tags{display:flex;gap:6px;padding:0 12px 8px}
        .tags input{flex:1}
        .tags button{height:32px;padding:0 9px;border:0;border-radius:8px;background:#ff5a36;color:#fff}
        #settings-layer{position:fixed;inset:72px 0 0;display:none;place-items:center;padding:16px;
          z-index:4;pointer-events:auto;background:rgba(8,9,12,.55);backdrop-filter:blur(6px)}
        :host([data-mode="settings"]) #settings-layer{display:grid}
        :host([data-mode="settings"]) #drawer,:host([data-mode="settings"]) #edge{visibility:hidden}
        :host([data-mode="more"]) #drawer,:host([data-mode="more"]) #edge{visibility:hidden}
        #downloads-layer{position:fixed;inset:72px 0 0;display:none;place-items:center;padding:16px;
          z-index:4;pointer-events:auto;background:rgba(8,9,12,.55);backdrop-filter:blur(6px)}
        :host([data-mode="downloads"]) #downloads-layer{display:grid}
        :host([data-mode="downloads"]) #drawer,:host([data-mode="downloads"]) #edge{visibility:hidden}
        #downloads-card{width:min(460px,calc(100vw - 32px));max-height:calc(100vh - 104px);
          overflow:auto;padding:18px 22px 14px;border:1px solid #e2e4e9;border-radius:14px;
          background:#fff;color:#1a1d24;box-shadow:0 24px 64px rgba(0,0,0,.18)}
        :host([data-dark="true"]) #downloads-card{background:#1e1f23;color:#eceef2;
          border-color:rgba(255,255,255,.08);box-shadow:0 24px 64px rgba(0,0,0,.55)}
        .downloads-head,.download-row,.downloads-foot{display:flex;align-items:center;gap:10px}
        .downloads-head,.downloads-foot{justify-content:space-between}
        .downloads-title{font-size:15px;font-weight:600}
        #download-list{display:grid;margin-top:10px}
        .download-row{min-height:54px;padding:9px 0;border-top:1px solid #eef0f4}
        :host([data-dark="true"]) .download-row{border-color:rgba(255,255,255,.06)}
        .download-copy{min-width:0;flex:1;display:grid;gap:3px}
        .download-name{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-weight:500}
        .download-source,.download-status{color:#6b7280;font-size:11px;overflow:hidden;text-overflow:ellipsis}
        :host([data-dark="true"]) .download-source,:host([data-dark="true"]) .download-status{color:#9aa0ab}
        .download-actions{display:flex;gap:6px}
        .download-actions button,.downloads-foot button{height:30px;padding:0 9px;border:0;
          border-radius:7px;background:rgba(90,100,120,.1)}
        .empty-downloads{padding:28px 8px;color:#6b7280;text-align:center;font-size:12px}
        :host([data-dark="true"]) .empty-downloads{color:#9aa0ab}
        #settings-card{width:min(440px,calc(100vw - 32px));max-height:calc(100vh - 32px);
          overflow:auto;padding:18px 22px 14px;border:1px solid #e2e4e9;border-radius:14px;
          background:#fff;color:#1a1d24;box-shadow:0 24px 64px rgba(0,0,0,.18);
          animation:settings-in 140ms ease-out both}
        :host([data-dark="true"]) #settings-card{background:#1e1f23;color:#eceef2;
          border-color:rgba(255,255,255,.08);box-shadow:0 24px 64px rgba(0,0,0,.55)}
        @keyframes settings-in{from{opacity:0;transform:translateY(6px) scale(.98)}
          to{opacity:1;transform:translateY(0) scale(1)}}
        .settings-head,.setting-row,.settings-foot{display:flex;align-items:center;
          justify-content:space-between;gap:14px}
        .settings-head{margin-bottom:8px}
        .settings-title{font-size:15px;font-weight:600}
        .setting-row{min-height:57px;padding:9px 0;border-top:1px solid #eef0f4}
        :host([data-dark="true"]) .setting-row,:host([data-dark="true"]) .settings-foot{
          border-color:rgba(255,255,255,.06)}
        .setting-copy{min-width:0;display:grid;gap:3px}
        .setting-name{font-size:13.5px;font-weight:500;line-height:1.2}
        .setting-help{color:#6b7280;font-size:11.5px;line-height:1.25}
        :host([data-dark="true"]) .setting-help{color:#9aa0ab}
        .setting-switch{position:relative;width:38px;height:22px;flex:0 0 38px;padding:0;
          border:0;border-radius:999px;background:#3a3d45;transition:background 120ms ease}
        .setting-switch:after{position:absolute;top:2px;left:2px;width:18px;height:18px;
          border-radius:50%;background:#fff;content:"";transition:transform 120ms ease}
        .setting-switch[aria-checked="true"]{background:#ff5a36}
        .setting-switch[aria-checked="true"]:after{transform:translateX(16px)}
        #setting-hibernate{width:148px;height:32px;padding:0 8px;border:1px solid #e2e4e9;
          border-radius:8px;background:#f6f7f9;color:inherit}
        :host([data-dark="true"]) #setting-hibernate{background:#292b31;color:#eceef2;
          border-color:rgba(255,255,255,.08)}
        .settings-foot{margin-top:8px;padding-top:12px;border-top:1px solid #eef0f4}
        .settings-note{max-width:270px;color:#6b7280;font-size:10.5px;line-height:1.4}
        :host([data-dark="true"]) .settings-note{color:#9aa0ab}
        .settings-reset{padding:5px 0 5px 8px;border:0;border-radius:5px;background:transparent;
          color:#6b7280;font-size:11px;white-space:nowrap}
        :host([data-dark="true"]) .settings-reset{color:#9aa0ab}
        @media(prefers-reduced-motion:reduce){#settings-card{animation:none}}
        @media(prefers-reduced-motion:reduce){#drawer{transition:none}}
      </style>
      <div id="scrim" aria-hidden="true"></div>
      <div id="edge" aria-hidden="true"></div>
      <aside id="drawer" aria-label="Francium browser panel">
        <div class="head">
          <span class="brand">Francium</span>
          <button class="icon" id="pin" aria-label="Pin sidebar" data-tooltip="Pin sidebar">
            <svg viewBox="0 0 20 20"><path d="M7 3h6l-1 5 3 3v1H5v-1l3-3-1-5Zm3 9v5"/></svg>
          </button>
          <button class="icon" id="close" aria-label="Close panel" data-tooltip="Close panel">
            <svg viewBox="0 0 20 20"><path d="m5 5 10 10M15 5 5 15"/></svg>
          </button>
        </div>
        <div id="workspace" class="workspace">
          <select id="workspaces" aria-label="Workspace"></select>
          <input id="workspace-name" class="workspace-name" placeholder="Workspace name" hidden>
          <button id="create-workspace" data-tooltip="Create workspace">+</button>
          <button id="sleep-workspace" data-tooltip="Hibernate this workspace">Sleep</button>
        </div>
        <input id="tab-search" class="search" type="search" placeholder="Filter tabs">
        <div id="tab-actions" class="toolbar">
          <button class="action" id="open-library">Bookmarks &amp; history</button>
          <button class="action" id="split-toggle">Split view</button>
        </div>
        <div id="tabs" role="list"></div>
        <section id="library">
          <div class="switcher">
            <button id="show-bookmarks" aria-pressed="true">Bookmarks</button>
            <button id="show-history" aria-pressed="false">History</button>
          </div>
          <div class="tags">
            <input id="tag-input" placeholder="Optional tags, comma-separated" aria-label="Bookmark tags">
            <button id="save-bookmark">Save page</button>
          </div>
          <input id="library-search" class="search" type="search" placeholder="Search title, URL, or tags">
          <div id="entries" role="list"></div>
        </section>
        <div id="context" role="menu">
          <button data-command="tab-sleep">Sleep tab</button>
          <button data-command="tab-sleep-others">Sleep other tabs</button>
          <button data-command="tab-group">Add to group…</button>
          <button data-command="split-with">Split view with this tab</button>
          <button data-command="tab-close-others">Close other tabs</button>
          <div id="group-entry" hidden>
            <input id="group-name" placeholder="Group name" aria-label="Group name">
            <button id="group-save">Save</button>
          </div>
        </div>
        <footer class="foot" id="summary">0 tabs · 0 hibernated</footer>
      </aside>
      <div class="splitter" id="splitter" data-tooltip="Drag to resize split view"></div>
      <div id="settings-layer">
        <main id="settings-card" role="dialog" aria-modal="true" aria-labelledby="settings-title">
          <div class="settings-head">
            <strong class="settings-title" id="settings-title">Francium Settings</strong>
            <button class="icon" id="settings-close" aria-label="Close settings">×</button>
          </div>
          <div class="setting-row"><div class="setting-copy"><span class="setting-name">Block ads and trackers</span>
            <span class="setting-help">Best-effort local request and DOM blocking</span></div>
            <button class="setting-switch" id="block_ads_trackers" role="switch" aria-checked="true"
              aria-label="Block ads and trackers"></button></div>
          <div class="setting-row"><div class="setting-copy"><span class="setting-name">Hide cookie banners</span>
            <span class="setting-help">Hide common consent popups automatically</span></div>
            <button class="setting-switch" id="hide_cookie_banners" role="switch" aria-checked="true"
              aria-label="Hide cookie banners"></button></div>
          <div class="setting-row"><div class="setting-copy"><span class="setting-name">Fingerprint noise</span>
            <span class="setting-help">Subtle Canvas, Audio, and hardware API noise</span></div>
            <button class="setting-switch" id="fingerprint_noise" role="switch" aria-checked="true"
              aria-label="Fingerprint noise"></button></div>
          <div class="setting-row"><div class="setting-copy"><span class="setting-name">Hibernate background tabs</span>
            <span class="setting-help">Release resources from idle tabs</span></div>
            <select id="setting-hibernate" aria-label="Background tab hibernation delay">
              <option value="5">After 5 minutes</option><option value="15">After 15 minutes</option>
              <option value="30">After 30 minutes</option><option value="0">Never</option></select></div>
          <div class="setting-row"><div class="setting-copy"><span class="setting-name">Strict HTTPS (block HTTP)</span>
            <span class="setting-help">Block insecure HTTP navigation</span></div>
            <button class="setting-switch" id="strict_https" role="switch" aria-checked="false"
              aria-label="Strict HTTPS"></button></div>
          <div class="setting-row"><div class="setting-copy"><span class="setting-name">Vertical tabs</span>
            <span class="setting-help">Use the vertical tabs and workspaces sidebar</span></div>
            <button class="setting-switch" id="vertical_tabs" role="switch" aria-checked="false"
              aria-label="Vertical tabs"></button></div>
          <div class="settings-foot">
            <span class="settings-note">Saved automatically · Rules run locally. Page scripts can bypass JS request blocking.</span>
            <button class="settings-reset" id="reset-settings">Reset defaults</button>
          </div>
        </main>
      </div>
      <div id="downloads-layer">
        <main id="downloads-card" role="dialog" aria-modal="true" aria-labelledby="downloads-title">
          <div class="downloads-head">
            <strong class="downloads-title" id="downloads-title">Downloads</strong>
            <button class="icon" id="downloads-close" aria-label="Close downloads">×</button>
          </div>
          <div id="download-list"></div>
          <div class="downloads-foot">
            <span class="download-status">Local download metadata · last 50</span>
            <button id="downloads-clear" type="button">Clear list</button>
          </div>
        </main>
      </div>`;

    document.documentElement.append(host);
    const post = message => {
      window.ipc?.postMessage(JSON.stringify(message));
      window.ipc?.postMessage(JSON.stringify({ cmd:"ui-click", control:message.cmd }));
    };
    const edge = root.getElementById("edge");
    const scrim = root.getElementById("scrim");
    const drawer = root.getElementById("drawer");
    const tabsNode = root.getElementById("tabs");
    const entriesNode = root.getElementById("entries");
    const downloadList = root.getElementById("download-list");
    const tabSearch = root.getElementById("tab-search");
    const librarySearch = root.getElementById("library-search");
    const context = root.getElementById("context");
    let panelState = null;
    let visibleRows = 40;
    let libraryKind = "bookmarks";
    let tabQuery = "";
    let entryQuery = "";
    let dragSplit = false;
    let lastRatio = 0;

    const setHover = value => {
      if (host.dataset.open !== "true" && host.dataset.focus !== "true") {
        host.dataset.hover = String(value);
      }
    };
    edge.addEventListener("pointerenter", () => {
      post({ cmd: "overlay-open" });
      setHover(true);
    });
    edge.addEventListener("pointerleave", () => {
      setHover(false);
      if (host.dataset.open !== "true" && host.dataset.mode === "") {
        post({ cmd: "overlay-close" });
      }
    });
    drawer.addEventListener("pointerleave", event => {
      if (event.clientX > 12 && host.dataset.open !== "true") {
        setHover(false);
        if (host.dataset.mode === "") post({ cmd: "overlay-close" });
      }
    });
    scrim.onclick = () => post({ cmd: "panel-close" });

    root.getElementById("pin").onclick = () => post({ cmd: "sidebar-pin" });
    root.getElementById("close").onclick = () => post({ cmd: "panel-close" });
    const workspaceInput = root.getElementById("workspace-name");
    const workspaceButton = root.getElementById("create-workspace");
    const submitWorkspace = () => {
      if (workspaceInput.hidden) {
        workspaceInput.hidden = false;
        root.getElementById("workspaces").hidden = true;
        workspaceButton.textContent = "✓";
        workspaceInput.focus();
        return;
      }
      if (workspaceInput.value.trim()) {
        post({ cmd: "workspace-create", name: workspaceInput.value.trim() });
      }
      workspaceInput.value = "";
      workspaceInput.hidden = true;
      root.getElementById("workspaces").hidden = false;
      workspaceButton.textContent = "+";
    };
    workspaceButton.onclick = submitWorkspace;
    workspaceInput.onkeydown = event => {
      if (event.key === "Enter") submitWorkspace();
      if (event.key === "Escape") {
        workspaceInput.value = "";
        workspaceInput.hidden = true;
        root.getElementById("workspaces").hidden = false;
        workspaceButton.textContent = "+";
      }
    };
    root.getElementById("sleep-workspace").onclick = () =>
      post({ cmd: "workspace-sleep" });
    root.getElementById("open-library").onclick = () =>
      post({ cmd: "library-open" });
    root.getElementById("split-toggle").onclick = () =>
      post({ cmd: "split-toggle" });
    root.getElementById("workspaces").onchange = event =>
      post({ cmd: "workspace-switch", name: event.target.value });
    root.getElementById("show-bookmarks").onclick = () => {
      libraryKind = "bookmarks";
      visibleRows = 40;
      renderLibrary();
    };
    root.getElementById("show-history").onclick = () => {
      libraryKind = "history";
      visibleRows = 40;
      renderLibrary();
    };
    root.getElementById("save-bookmark").onclick = () => {
      const tags = root.getElementById("tag-input").value
        .split(",").map(tag => tag.trim()).filter(Boolean).slice(0, 20);
      post({ cmd: "bookmark-add", tags });
    };
    const settingKeys = [
      "block_ads_trackers",
      "hide_cookie_banners",
      "fingerprint_noise",
      "strict_https",
      "vertical_tabs"
    ];
    for (const key of settingKeys) {
      root.getElementById(key).onclick = event => {
        const control = event.currentTarget;
        const value = control.getAttribute("aria-checked") !== "true";
        control.setAttribute("aria-checked", String(value));
        post({ cmd: "setting", key, value });
      };
    }
    root.getElementById("setting-hibernate").onchange = event =>
      post({ cmd: "setting", key: "tab_hibernate_minutes", value: Number(event.target.value) });
    root.getElementById("settings-close").onclick = () => post({ cmd: "panel-close" });
    root.getElementById("downloads-close").onclick = () => post({ cmd: "panel-close" });
    root.getElementById("downloads-clear").onclick = () => post({ cmd: "downloads-clear" });
    root.getElementById("settings-layer").onclick = event => {
      if (event.target.id === "settings-layer") post({ cmd: "panel-close" });
    };
    root.getElementById("reset-settings").onclick = () => {
      const defaults = {
        block_ads_trackers: true,
        hide_cookie_banners: true,
        fingerprint_noise: true,
        tab_hibernate_minutes: 15,
        strict_https: false,
        vertical_tabs: false
      };
      for (const [key, value] of Object.entries(defaults)) post({ cmd: "setting", key, value });
    };
    tabSearch.oninput = () => {
      tabQuery = tabSearch.value.trim().toLocaleLowerCase();
      visibleRows = 40;
      renderTabs();
    };
    librarySearch.oninput = () => {
      entryQuery = librarySearch.value.trim().toLocaleLowerCase();
      visibleRows = 40;
      renderLibrary();
    };
    context.addEventListener("click", event => {
      const button = event.target.closest("button[data-command]");
      if (!button || !panelState) return;
      const message = { cmd: button.dataset.command, id: panelState.context_tab };
      if (message.cmd === "tab-group") {
        const entry = root.getElementById("group-entry");
        entry.hidden = false;
        root.getElementById("group-name").focus();
        return;
      }
      post(message);
    });
    root.getElementById("group-save").onclick = () => {
      const name = root.getElementById("group-name").value.trim();
      if (!name || !panelState?.context_tab) return;
      post({ cmd: "tab-group", id: panelState.context_tab, name });
      root.getElementById("group-name").value = "";
      root.getElementById("group-entry").hidden = true;
    };
    root.getElementById("group-name").onkeydown = event => {
      if (event.key === "Enter") root.getElementById("group-save").click();
      if (event.key === "Escape") root.getElementById("group-entry").hidden = true;
    };
    root.getElementById("splitter").addEventListener("pointerdown", event => {
      dragSplit = true;
      lastRatio = panelState?.split?.ratio || 0.5;
      event.currentTarget.setPointerCapture(event.pointerId);
      event.preventDefault();
    });
    root.getElementById("splitter").addEventListener("pointermove", event => {
      if (!dragSplit || !panelState?.split) return;
      const x = event.clientX + (panelState.split.side === "right" ?
        panelState.split.left_width : 0);
      const ratio = Math.max(0.25, Math.min(0.75, x / panelState.window_width));
      if (Math.abs(ratio - lastRatio) < 0.012) return;
      lastRatio = ratio;
      post({ cmd: "split-ratio", ratio });
    });
    root.getElementById("splitter").addEventListener("pointerup", () => {
      dragSplit = false;
    });
    entriesNode.addEventListener("click", event => {
      const button = event.target.closest("button[data-action]");
      if (button) {
        const entry = panelState?.[libraryKind]?.[Number(button.dataset.index)];
        if (!entry) return;
        if (button.dataset.action === "remove") {
          post({ cmd: "bookmark-remove", url: entry.url });
        } else {
          post({ cmd: "navigate", value: entry.url });
        }
        return;
      }
      const row = event.target.closest("[data-entry]");
      if (!row) return;
      const entry = panelState?.[libraryKind]?.[Number(row.dataset.entry)];
      if (entry?.url) post({ cmd: "navigate", value: entry.url });
    });

    function renderTabs() {
      if (!panelState) return;
      const matches = panelState.tabs.filter(tab =>
        tab.workspace === panelState.active_workspace &&
        (!tabQuery || `${tab.title} ${tab.url} ${tab.group || ""}`.toLocaleLowerCase().includes(tabQuery)));
      tabsNode.replaceChildren();
      for (const [index, tab] of matches.slice(0, visibleRows).entries()) {
        const row = document.createElement("div");
        row.className = "tab" + (tab.id === panelState.active ? " active" : "") +
          (tab.dimmed ? " dim" : "");
        row.setAttribute("role", "listitem");
        const favicon = tab.favicon ? document.createElement("img") : document.createElement("span");
        favicon.className = tab.favicon ? "fav" : "fallback";
        if (tab.favicon) { favicon.src = tab.favicon; favicon.alt = ""; }
        const name = document.createElement("button");
        name.className = "name";
        name.textContent = `${tab.title || "New tab"}${tab.group ? ` · ${tab.group}` : ""}`;
        name.dataset.tooltip = `${tab.title || "New tab"}${tab.hibernated ? " · Hibernated" : ""}`;
        name.onclick = () => post({ cmd: "switch", id: tab.id });
        name.oncontextmenu = event => {
          event.preventDefault();
          post({ cmd: "tab-menu", id: tab.id });
        };
        const status = document.createElement("span");
        status.className = "hint";
        status.textContent = tab.hibernated ? "sleep" : "";
        const close = document.createElement("button");
        close.className = "small";
        close.textContent = "×";
        close.dataset.tooltip = "Close tab";
        close.onclick = () => post({ cmd: "close", id: tab.id });
        row.append(favicon, name, status, close);
        tabsNode.append(row);
      }
      if (matches.length > visibleRows) {
        const more = document.createElement("button");
        more.className = "action";
        more.textContent = `Show ${Math.min(40, matches.length - visibleRows)} more`;
        more.onclick = () => { visibleRows += 40; renderTabs(); };
        tabsNode.append(more);
      }
    }

    function renderLibrary() {
      if (!panelState) return;
      root.getElementById("show-bookmarks").setAttribute("aria-pressed", String(libraryKind === "bookmarks"));
      root.getElementById("show-history").setAttribute("aria-pressed", String(libraryKind === "history"));
      const source = panelState[libraryKind] || [];
      const matches = source.map((entry, index) => ({ entry, index }))
        .filter(({ entry }) => !entryQuery ||
          `${entry.title} ${entry.url} ${(entry.tags || []).join(" ")}`.toLocaleLowerCase().includes(entryQuery));
      entriesNode.replaceChildren();
      for (const { entry, index } of matches.slice(0, visibleRows)) {
        const row = document.createElement("div");
        row.className = "entry";
        row.dataset.entry = index;
        const name = document.createElement("span");
        name.className = "name";
        name.textContent = entry.title || entry.url;
        name.dataset.tooltip = `${entry.title || ""} ${entry.url}`;
        row.append(name);
        if (libraryKind === "bookmarks") {
          const remove = document.createElement("button");
          remove.className = "small";
          remove.dataset.action = "remove";
          remove.dataset.index = index;
          remove.textContent = "×";
          remove.dataset.tooltip = "Remove bookmark";
          row.append(remove);
        }

        function renderDownloads() {
          if (!panelState) return;
          downloadList.replaceChildren();
          const downloads = panelState.downloads || [];
          if (!downloads.length) {
            const empty = document.createElement("div");
            empty.className = "empty-downloads";
            empty.textContent = "No downloads yet";
            downloadList.append(empty);
            return;
          }
          for (const download of downloads) {
            const row = document.createElement("div");
            row.className = "download-row";
            const copy = document.createElement("div");
            copy.className = "download-copy";
            const name = document.createElement("span");
            name.className = "download-name";
            name.textContent = download.filename;
            const source = document.createElement("span");
            source.className = "download-source";
            source.textContent = download.url;
            const status = document.createElement("span");
            status.className = "download-status";
            status.textContent = download.status;
            copy.append(name, source, status);
            const actions = document.createElement("div");
            actions.className = "download-actions";
            if (download.path) {
              const open = document.createElement("button");
              open.textContent = "Open folder";
              open.onclick = () => post({ cmd: "download-open-folder", path: download.path });
              actions.append(open);
            }
            const remove = document.createElement("button");
            remove.textContent = "Remove";
            remove.onclick = () => post({ cmd: "download-remove", url: download.url });
            actions.append(remove);
            row.append(copy, actions);
            downloadList.append(row);
          }
        }
        entriesNode.append(row);
      }
      if (matches.length > visibleRows) {
        const more = document.createElement("button");
        more.className = "action";
        more.textContent = `Show ${Math.min(40, matches.length - visibleRows)} more`;
        more.onclick = () => { visibleRows += 40; renderLibrary(); };
        entriesNode.append(more);
      }
    }

    window.__franciumSetPanelState = state => {
      panelState = state;
      host.dataset.open = String(state.open);
      host.dataset.pinned = String(state.pinned);
      host.dataset.mode = state.mode || "";
      host.dataset.focus = String(state.focus_mode);
      host.dataset.compact = String(state.compact_mode);
      host.dataset.dark = String(window.matchMedia("(prefers-color-scheme: dark)").matches);
      if (state.mode !== "context") root.getElementById("group-entry").hidden = true;
      const workspace = root.getElementById("workspaces");
      workspace.replaceChildren();
      workspace.hidden = !workspaceInput.hidden;
      for (const name of state.workspaces) {
        const option = document.createElement("option");
        option.value = name;
        option.textContent = name;
        option.selected = name === state.active_workspace;
        workspace.append(option);
      }
      root.getElementById("summary").textContent =
        `${state.tab_count} tabs · ${state.hibernated_count} hibernated`;
      const split = state.split;
      host.dataset.split = split ? split.side : "";
      root.getElementById("split-toggle").textContent = split ? "Close split view" : "Split view";
      for (const key of settingKeys) {
        root.getElementById(key).setAttribute("aria-checked", String(state.settings[key]));
      }
      root.getElementById("setting-hibernate").value = state.settings.tab_hibernate_minutes;
      context.dataset.tab = state.context_tab || "";
      renderTabs();
      if (state.mode === "library") renderLibrary();
      if (state.mode === "downloads") renderDownloads();
    };
    window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", event => {
      host.dataset.dark = String(event.matches);
    });
    window.addEventListener("keydown", event => {
      if (event.key === "Escape" &&
        (host.dataset.open === "true" || host.dataset.hover === "true")) {
        post({ cmd: "panel-close" });
      }
    });
    window.ipc?.postMessage(JSON.stringify({ cmd: "browser-overlay-ready" }));
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", start, { once: true });
  } else {
    start();
  }
})();
