(() => {
  const francium = window.francium;
  if (!francium) return;
  const { send, emit, el, icon, favicon } = francium;
  const $ = id => document.getElementById(id);
  const layer = $("overlay-layer");
  const content = $("overlay-content");
  const sidebar = $("sidebar");
  const views = {};
  let layout = "topbar";

  $("scrim").addEventListener("click", () => send("overlay-close"));

  const button = (className, iconName, label, onClick, tip) => {
    const node = el("button", className);
    node.type = "button";
    if (iconName) node.append(icon(iconName));
    if (label) node.append(el("span", "", label));
    if (tip) {
      node.dataset.tip = tip;
      node.setAttribute("aria-label", tip);
    }
    node.addEventListener("click", onClick);
    return node;
  };
  const input = (className, placeholder) => {
    const node = el("input", className);
    node.autocomplete = "off";
    node.spellcheck = false;
    node.placeholder = placeholder;
    node.setAttribute("aria-label", placeholder);
    return node;
  };
  const host = url => {
    if (url.startsWith("data:")) return "this page";
    try {
      return new URL(url.replace(/^blob:/, "")).host || url;
    } catch {
      return url;
    }
  };
  // Lists are rebuilt only when their data changes, which keeps hover state,
  // focus, and scroll position stable across background re-renders.
  const changed = (node, data) => {
    const signature = JSON.stringify(data);
    if (node.dataset.signature === signature) return false;
    node.dataset.signature = signature;
    return true;
  };
  const card = (name, title) => {
    const node = el("section", `card card-${name}`);
    node.id = `${name}-card`;
    node.hidden = true;
    node.setAttribute("role", "dialog");
    node.setAttribute("aria-label", title);
    const head = el("header", "card-head");
    head.append(el("strong", "", title),
      button("tool small", "close", "", () => send("overlay-close"), "Close · Esc"));
    node.append(head);
    content.append(node);
    return node;
  };
  const showCard = name => {
    layer.hidden = false;
    for (const [key, view] of Object.entries(views)) view.node.hidden = key !== name;
  };

  // ---- Settings -----------------------------------------------------------
  const DEFAULTS = {
    block_ads_trackers: true,
    hide_cookie_banners: true,
    fingerprint_noise: true,
    glass_ui: false,
    layout_mode: "topbar",
    vertical_tabs: false,
    tab_hibernate_minutes: 15,
    strict_https: false
  };
  const HELP = {
    block_ads_trackers: ["Block ads and trackers", "Best-effort local rules; page scripts can bypass them"],
    hide_cookie_banners: ["Hide cookie banners", "Hide common consent popups automatically"],
    fingerprint_noise: ["Fingerprint noise", "Subtle canvas, audio and hardware API noise"],
    strict_https: ["Strict HTTPS", "Block insecure HTTP instead of upgrading it"],
    glass_ui: ["Glass UI", "Frosted, translucent toolbar and panels"],
    layout_mode: ["Layout mode", "Where tabs and browser controls live"],
    vertical_tabs: ["Vertical tabs", "Dock the tab and workspace sidebar"],
    tab_hibernate_minutes: ["Hibernate background tabs", "Release memory held by idle tabs"]
  };
  const OPTIONS = {
    layout_mode: [["topbar", "Top bar"], ["sidebar", "Sidebar"], ["rail", "Slim rail"]],
    tab_hibernate_minutes: [["5", "After 5 minutes"], ["15", "After 15 minutes"],
      ["30", "After 30 minutes"], ["0", "Never"]]
  };
  const GROUPS = [
    ["Privacy & blocking", ["block_ads_trackers", "hide_cookie_banners", "fingerprint_noise", "strict_https"]],
    ["Appearance & layout", ["glass_ui", "layout_mode", "vertical_tabs"]],
    ["Performance", ["tab_hibernate_minutes"]]
  ];

  const buildSettings = () => {
    const node = card("settings", "Settings");
    const body = el("div", "card-body");
    const controls = {};
    let rows = null;
    let sites = null;
    let grants = null;
    const renderPermissions = saved => {
      if (!changed(grants, saved)) return;
      grants.replaceChildren();
      if (!saved.length) grants.append(el("p", "setting-help", "No saved site permissions."));
      for (const { origin, allow } of saved) {
        const row = el("div", "exception permission");
        const copy = el("div", "setting-copy");
        copy.append(el("span", "row-title", origin),
          el("span", "row-sub", `Notifications · ${allow ? "Allowed" : "Blocked"}`));
        row.append(copy,
          button("pill", "", "Remove", () => send("remove-permission", { origin })));
        grants.append(row);
      }
    };
    const renderSites = origins => {
      if (!changed(sites, origins)) return;
      sites.replaceChildren();
      if (!origins.length) sites.append(el("p", "setting-help", "None"));
      for (const origin of origins) {
        const row = el("div", "exception");
        row.append(el("span", "row-title", origin),
          button("pill", "", "Remove", () => send("remove-site-exception", { origin })));
        sites.append(row);
      }
    };
    const settingRow = key => {
      const [label, help] = HELP[key];
      const options = OPTIONS[key];
      const row = el("div", "setting");
      const copy = el("div", "setting-copy");
      copy.append(el("span", "setting-label", label), el("span", "setting-help", help));
      row.append(copy);
      if (options) {
        const wrap = el("span", "select");
        const select = el("select");
        select.id = `setting-${key}`;
        select.setAttribute("aria-label", label);
        for (const [value, text] of options) {
          const option = el("option", "", text);
          option.value = value;
          select.append(option);
        }
        select.addEventListener("change", () => send("set-setting", {
          key,
          value: key === "tab_hibernate_minutes" ? Number(select.value) : select.value
        }));
        wrap.append(select, icon("chevron"));
        row.append(wrap);
        controls[key] = value => { select.value = String(value); };
      } else {
        const toggle = button("switch", "", "", () => {
          const value = toggle.getAttribute("aria-checked") !== "true";
          toggle.setAttribute("aria-checked", String(value));
          send("set-setting", { key, value });
        });
        toggle.id = `setting-${key}`;
        toggle.setAttribute("role", "switch");
        toggle.setAttribute("aria-label", label);
        row.append(toggle);
        controls[key] = value => toggle.setAttribute("aria-checked", String(Boolean(value)));
      }
      rows.append(row);
    };
    for (const [title, keys] of GROUPS) {
      const group = el("section", "settings-group");
      rows = el("div", "settings-rows");
      group.append(el("h3", "", title), rows);
      body.append(group);
      keys.forEach(settingRow);
      if (title.startsWith("Privacy")) {
        sites = el("div", "exception-list");
        group.append(el("h4", "", "Sites with blocking turned off"), sites);
        grants = el("div", "exception-list");
        group.append(el("h4", "", "Saved site permissions"), grants);
      }
    }
    const foot = el("footer", "card-foot");
    foot.append(el("span", "", "Saved automatically · Rules run locally"),
      button("pill", "", "Reset defaults", () => {
        for (const [key, value] of Object.entries(DEFAULTS)) send("set-setting", { key, value });
      }));
    node.append(body, foot);
    return {
      node,
      update: (settings, exceptions, permissions) => {
        for (const [key, apply] of Object.entries(controls)) apply(settings[key]);
        renderSites(exceptions);
        renderPermissions(permissions);
      }
    };
  };

  window.showFranciumSettings = (settings, exceptions, permissions) => {
    views.settings ||= buildSettings();
    views.settings.update(settings, exceptions || [], permissions || []);
    showCard("settings");
  };

  // ---- Downloads ----------------------------------------------------------
  const size = bytes => bytes < 1024 ? `${bytes} B`
    : bytes < 1048576 ? `${(bytes / 1024).toFixed(0)} KB`
      : `${(bytes / 1048576).toFixed(1)} MB`;
  const STATUS = {
    downloading: "Downloading",
    pending: "Waiting for your answer",
    done: "Done",
    cancelled: "Cancelled",
    failed: "Failed",
    discarded: "Discarded",
    interrupted: "Interrupted"
  };
  const describe = download => {
    const parts = [STATUS[download.status] || download.status];
    if (download.status === "downloading") {
      if (download.total) {
        parts.push(`${Math.min(100, Math.floor(download.received * 100 / download.total))}%`,
          `${size(download.received)} of ${size(download.total)}`);
      } else {
        parts.push(size(download.received));
      }
    } else if (download.status === "done" && download.received) {
      parts.push(size(download.received));
    }
    parts.push(host(download.url));
    return parts.join(" · ");
  };
  const buildDownloads = () => {
    const node = card("downloads", "Downloads");
    const list = el("div", "card-body list");
    const foot = el("footer", "card-foot");
    const clear = button("button", "", "Clear list", () => send("downloads-clear"));
    foot.append(button("button", "folder", "Open Downloads folder",
      () => send("download-open-folder", { path: null })), clear);
    node.append(list, foot);
    const progress = new Map();
    return {
      node,
      update: items => {
        clear.disabled = !items.some(item => !["downloading", "pending"].includes(item.status));
        // Rows are rebuilt only when their buttons change; progress is patched
        // in place so that a click on Cancel is never lost to a re-render.
        if (changed(list, items.map(item => [item.id, item.status, item.filename]))) {
          list.replaceChildren();
          progress.clear();
          if (!items.length) list.append(el("p", "empty", "No downloads yet"));
          for (const download of items) {
            const active = download.status === "downloading" || download.status === "pending";
            const row = el("div", "row download");
            row.dataset.status = download.status;
            const copy = el("div", "row-copy");
            const detail = el("span", "row-sub");
            copy.append(el("span", "row-title", download.filename), detail);
            const bar = el("progress");
            bar.max = 100;
            if (download.status === "downloading") copy.append(bar);
            row.append(icon("file"), copy);
            if (download.status === "done" && download.path) {
              row.append(button("tool small", "folder", "",
                () => send("download-open-folder", { path: download.path }), "Show in folder"));
            }
            if (download.status === "downloading") {
              const cancel = button("pill", "", "Cancel",
                () => send("download-cancel", { id: download.id }));
              cancel.dataset.action = "cancel";
              row.append(cancel);
            }
            if (!active) {
              const remove = button("tool small", "close", "",
                () => send("download-remove", { id: download.id }), "Remove from list");
              remove.dataset.action = "remove";
              row.append(remove);
            }
            list.append(row);
            progress.set(download.id, { detail, bar });
          }
        }
        for (const download of items) {
          const row = progress.get(download.id);
          if (!row) continue;
          row.detail.textContent = describe(download);
          if (download.total) {
            row.bar.value = download.received * 100 / download.total;
          } else {
            row.bar.removeAttribute("value");
          }
        }
      }
    };
  };

  // ---- Questions: risky downloads and notification permission ------------
  const buildPrompt = () => {
    const node = card("prompt", "Francium needs an answer");
    node.setAttribute("role", "alertdialog");
    const body = el("div", "card-body");
    const foot = el("footer", "card-foot prompt-actions");
    node.append(body, foot);
    let shown = null;
    return {
      node,
      update: prompt => {
        if (!prompt || prompt.key === shown) return;
        shown = prompt.key;
        const answer = (choice, label, primary) => {
          const item = button(primary ? "button primary" : "button", "", label,
            () => send("prompt-answer", { key: prompt.key, choice }));
          item.dataset.choice = choice;
          return item;
        };
        const title = node.querySelector(".card-head strong");
        if (prompt.type === "download") {
          title.textContent = "Keep this file?";
          body.replaceChildren(el("p", "prompt-subject", prompt.filename),
            el("p", "setting-help", `From ${host(prompt.url)}. This type of file can run programs `
              + "on your PC. Keep it only if you trust the site."));
          foot.replaceChildren(answer("keep", "Keep"), answer("discard", "Discard", true));
        } else {
          title.textContent = "Permission request";
          body.replaceChildren(el("p", "prompt-subject", host(prompt.origin)),
            el("p", "setting-help", `Wants to show ${prompt.name}.`));
          foot.replaceChildren(answer("block", "Block", true), answer("once", "Allow once"),
            answer("site", "Allow on this site"));
        }
        // Enter must give the safe answer.
        requestAnimationFrame(() => foot.querySelector(".primary")?.focus());
      }
    };
  };

  window.showFranciumDownloads = items => {
    views.downloads ||= buildDownloads();
    views.downloads.update(items || []);
    showCard("downloads");
  };

  // ---- Sidebar ------------------------------------------------------------
  const SPACE_COLORS = ["#2563eb", "#0d9488", "#7c3aed", "#db2777", "#ca8a04", "#059669"];
  // Stable per name, so a workspace keeps its colour across restarts.
  const spaceColor = name => name === "Default" ? "#ff5a36"
    : SPACE_COLORS[[...name].reduce((sum, letter) => sum + letter.codePointAt(0), 0) % SPACE_COLORS.length];
  let sidebarView = null;
  const buildSidebar = () => {
    let state = null;
    const searchBox = el("label", "side-search");
    const search = input("", "Search tabs");
    search.id = "tab-search";
    searchBox.append(icon("search"), search, el("kbd", "", "Ctrl+K"));

    const badge = (tint, iconName) => {
      const node = el("span", `badge tint-${tint}`);
      node.append(icon(iconName));
      return node;
    };
    const kpis = el("div", "kpis");
    const kpi = (className, tint, iconName, caption) => {
      const node = el("div", `kpi ${className}`);
      const copy = el("div");
      const value = el("strong");
      copy.append(value, el("span", "", caption));
      node.append(badge(tint, iconName), copy);
      kpis.append(node);
      return value;
    };
    const shieldValue = kpi("shield", "green", "shield", "Shield");
    const idleValue = kpi("idle", "amber", "moon", "idle / asleep");

    const quick = el("div", "quick");
    for (const [cmd, iconName, tint, label, tip] of [["shield-open", "shield", "green", "Shield", "Privacy shield"],
      ["sleep-others", "broom", "blue", "Clean up", "Hibernate idle tabs"],
      ["new", "plus", "orange", "New tab", "New tab · Ctrl+T"]]) {
      const item = button("quick-card", "", "", () => send(cmd), tip);
      item.dataset.quick = cmd;
      item.append(badge(tint, iconName), el("span", "", label), el("i", "dot"));
      quick.append(item);
    }

    const section = el("div", "side-section");
    const creator = el("form", "side-create");
    creator.hidden = true;
    const name = input("field", "Workspace name (optional)");
    name.maxLength = 48;
    const confirm = el("button", "tool small");
    confirm.type = "submit";
    confirm.dataset.tip = "Create workspace";
    confirm.setAttribute("aria-label", "Create workspace");
    confirm.append(icon("check"));
    creator.append(name, confirm);
    const add = button("tool small", "plus", "", () => {
      creator.hidden = !creator.hidden;
      if (!creator.hidden) name.focus();
    }, "New workspace");
    add.id = "workspace-add";
    section.append(el("span", "", "Workspaces"), add);
    creator.addEventListener("submit", event => {
      event.preventDefault();
      send("new-workspace", { name: name.value.trim() });
      name.value = "";
      creator.hidden = true;
    });
    name.addEventListener("keydown", event => {
      if (event.key === "Escape") {
        event.stopPropagation();
        creator.hidden = true;
      }
    });

    const list = el("div", "side-list");
    const foot = el("div", "side-foot");
    const orb = button("orb", "", "", () => send("home"), "Home");
    orb.textContent = "F";
    foot.append(button("side-settings", "gear", "Settings", () => send("settings")), orb);
    sidebar.append(searchBox, kpis, quick, section, creator, list, foot);

    const tabRow = (tab, showWorkspace) => {
      const row = el("div", "side-tab");
      row.classList.toggle("active", tab.id === state.active);
      row.classList.toggle("hibernated", tab.hibernated);
      row.dataset.id = tab.id;
      const open = el("button", "side-tab-open");
      open.type = "button";
      open.append(favicon(tab), el("span", "side-tab-title", tab.title || "New tab"));
      const chip = showWorkspace ? tab.workspace : tab.group;
      if (chip) open.append(el("span", "chip", chip));
      if (tab.hibernated) open.append(icon("moon"));
      open.addEventListener("click", () => send("switch", { id: tab.id }));
      row.addEventListener("contextmenu", event => {
        event.preventDefault();
        francium.menuPoint = { x: event.clientX, y: event.clientY };
        send("tab-menu", { id: tab.id });
      });
      row.append(open, button("tool small side-tab-close", "close", "",
        () => send("close", { id: tab.id }), "Close tab"));
      return row;
    };

    const renderList = () => {
      const query = search.value.trim().toLocaleLowerCase();
      const data = [query, state.active, state.active_workspace, state.workspaces,
        state.tabs.map(tab => [tab.id, tab.title, tab.url, tab.favicon, tab.hibernated,
          tab.workspace, tab.group])];
      if (!changed(list, data)) return;
      list.replaceChildren();
      if (query) {
        const matches = state.tabs.filter(tab =>
          `${tab.title} ${tab.url} ${tab.group || ""}`.toLocaleLowerCase().includes(query));
        for (const tab of matches.slice(0, 100)) list.append(tabRow(tab, true));
        if (!matches.length) list.append(el("p", "empty", "No matching tabs"));
        return;
      }
      for (const workspace of state.workspaces) {
        const tabs = state.tabs.filter(tab => tab.workspace === workspace);
        const current = workspace === state.active_workspace;
        const row = el("div", current ? "workspace current" : "workspace");
        const open = button("workspace-open", "", workspace,
          () => send("workspace-switch", { name: workspace }));
        const mark = el("span", "space-badge",
          workspace === "Default" ? "F" : [...workspace][0]?.toLocaleUpperCase() || "W");
        mark.style.setProperty("--space", spaceColor(workspace));
        open.prepend(mark);
        open.append(el("span", "count", tabs.length));
        row.append(open);
        if (current) {
          row.append(button("tool small", "moon", "", () => send("workspace-sleep"),
            "Hibernate workspace"));
        }
        list.append(row);
        if (current) {
          for (const tab of tabs) list.append(tabRow(tab, false));
        }
      }
    };
    search.addEventListener("input", renderList);
    search.addEventListener("keydown", event => {
      if (event.key === "Enter") {
        const first = list.querySelector(".side-tab-open");
        if (first) first.click();
      }
    });

    return {
      search,
      update: next => {
        state = next;
        const blocked = (next.privacy?.ads || 0) + (next.privacy?.trackers || 0) +
          (next.privacy?.banners || 0);
        shieldValue.textContent = next.shield_active ? `${blocked} blocked` : "Paused";
        const idle = next.tabs.filter(tab => tab.dimmed && !tab.hibernated).length;
        idleValue.textContent = `${idle} / ${next.tabs.filter(tab => tab.hibernated).length}`;
        renderList();
      }
    };
  };

  window.showFranciumSidebar = state => {
    sidebarView ||= buildSidebar();
    layout = state.layout;
    sidebarView.update(state);
    sidebar.hidden = false;
    sidebar.classList.toggle("docked", state.layout === "sidebar");
    if (state.panel === "sidebar") {
      layer.hidden = false;
      for (const view of Object.values(views)) view.node.hidden = true;
    }
  };
  window.franciumFocusTabSearch = () => {
    sidebarView?.search.focus();
    sidebarView?.search.select();
  };

  // ---- Bookmarks and history ---------------------------------------------
  const buildLibrary = () => {
    let state = null;
    let kind = "bookmarks";
    const node = card("bookmarks", "Bookmarks & history");
    const body = el("div", "card-body");
    const tabs = el("div", "segmented");
    const save = el("div", "inline");
    const tags = input("field", "Tags, comma-separated (optional)");
    const saveButton = button("button primary", "bookmark", "Bookmark page", () => {
      const values = tags.value.split(",").map(tag => tag.trim()).filter(Boolean).slice(0, 20);
      send("bookmark-add", { tags: values });
      tags.value = "";
    });
    save.append(tags, saveButton);
    const search = input("field", "Search title, address or tags");
    const list = el("div", "list");

    const render = () => {
      const query = search.value.trim().toLocaleLowerCase();
      const entries = (state?.[kind] || []).filter(entry =>
        `${entry.title} ${entry.url} ${(entry.tags || []).join(" ")}`
          .toLocaleLowerCase().includes(query));
      if (!changed(list, [kind, query, entries])) return;
      list.replaceChildren();
      if (!entries.length) {
        list.append(el("p", "empty", kind === "bookmarks" ? "No bookmarks yet" : "No history yet"));
      }
      for (const entry of entries.slice(0, 100)) {
        const row = el("div", "row");
        const open = el("button", "row-copy row-open");
        open.type = "button";
        const detail = entry.tags?.length ? `${host(entry.url)} · ${entry.tags.join(", ")}`
          : host(entry.url);
        open.append(el("span", "row-title", entry.title || entry.url),
          el("span", "row-sub", detail));
        open.addEventListener("click", () => send("navigate", { value: entry.url }));
        row.append(open);
        if (kind === "bookmarks") {
          row.append(button("tool small", "close", "",
            () => send("bookmark-remove", { url: entry.url }), "Remove bookmark"));
        }
        list.append(row);
      }
    };
    for (const [value, label] of [["bookmarks", "Bookmarks"], ["history", "History"]]) {
      const tab = button("", "", label, () => {
        kind = value;
        for (const other of tabs.children) {
          other.setAttribute("aria-pressed", String(other === tab));
        }
        render();
      });
      tab.setAttribute("aria-pressed", String(value === kind));
      tabs.append(tab);
    }
    search.addEventListener("input", render);
    body.append(tabs, save, search, list);
    node.append(body);
    return {
      node,
      update: next => {
        state = next;
        saveButton.disabled = next.is_new_tab;
        render();
      }
    };
  };

  // ---- Tab context menu ---------------------------------------------------
  const buildContext = () => {
    let target = null;
    let state = null;
    const node = el("section", "popover context-menu");
    node.id = "context-menu";
    node.hidden = true;
    node.setAttribute("role", "menu");
    const item = (cmd, iconName, label) => {
      const entry = button("", iconName, label, () => send(cmd, { id: target }));
      entry.dataset.action = cmd;
      entry.setAttribute("role", "menuitem");
      return entry;
    };
    const group = el("form", "side-create");
    group.hidden = true;
    const name = input("field", "Group name");
    name.maxLength = 48;
    const save = el("button", "button primary", "Save");
    save.type = "submit";
    group.append(name, save);
    group.addEventListener("submit", event => {
      event.preventDefault();
      if (name.value.trim()) send("tab-group", { id: target, name: name.value.trim() });
    });
    const addGroup = button("", "layers", "Add to group…", () => {
      group.hidden = false;
      name.focus();
    });
    node.append(item("tab-sleep", "moon", "Sleep tab"),
      item("sleep-others", "broom", "Sleep other tabs"),
      addGroup, group,
      item("split-with", "split", "Split view with this tab"),
      el("hr"),
      item("close", "close", "Close tab"),
      item("tab-close-others", "close", "Close other tabs"));
    content.append(node);
    return {
      node,
      update: next => {
        const fresh = target !== next.context_tab || node.hidden;
        target = next.context_tab;
        state = next;
        const tab = state.tabs.find(entry => entry.id === target);
        node.querySelector('[data-action="tab-sleep"]').disabled =
          !tab || tab.is_new_tab || tab.hibernated;
        node.querySelector('[data-action="split-with"]').disabled =
          !tab || tab.id === state.active || tab.workspace !== state.active_workspace;
        if (fresh) {
          group.hidden = true;
          name.value = tab?.group || "";
        }
      },
      place: () => {
        const view = document.documentElement;
        const size = node.getBoundingClientRect();
        const point = francium.menuPoint;
        node.style.left = `${Math.max(8, Math.min(point.x, view.clientWidth - size.width - 8))}px`;
        node.style.top = `${Math.max(8, Math.min(point.y + 8, view.clientHeight - size.height - 8))}px`;
      }
    };
  };

  // ---- Command card (the `command-open` IPC command) ----------------------
  const buildCommand = () => {
    const node = el("section", "card card-command");
    node.id = "command-card";
    node.hidden = true;
    node.setAttribute("role", "dialog");
    node.setAttribute("aria-label", "Search or enter address");
    const box = el("div", "command-box");
    const field = input("", "Search the web or type an address / !bang");
    field.id = "command-input";
    box.append(icon("search"), field);
    const row = el("div", "command-actions");
    const nav = {};
    for (const [cmd, iconName, tip] of [["back", "back", "Back"], ["forward", "forward", "Forward"],
      ["reload", "reload", "Reload"], ["home", "home", "Home"], ["new", "plus", "New tab"]]) {
      nav[cmd] = button("tool", iconName, "", () => send(cmd), tip);
      row.append(nav[cmd]);
    }
    row.append(el("span", "spacer"),
      button("tool", "more", "", () => send("more"), "More"));
    node.append(box, row);
    content.append(node);
    field.addEventListener("keydown", event => {
      if (event.key === "Enter" && field.value.trim()) emit("navigate", { value: field.value });
    });
    return {
      node,
      field,
      update: next => {
        nav.back.disabled = !next.can_back;
        nav.forward.disabled = !next.can_forward;
        if (node.hidden) field.value = next.url || "";
      }
    };
  };
  // ---- Visibility ---------------------------------------------------------
  window.franciumOverlayRender = state => {
    layout = state.layout;
    const panel = state.panel;
    layer.hidden = !panel;
    if (panel !== "sidebar" && layout !== "sidebar") sidebar.hidden = true;
    if (panel === "bookmarks") {
      views.bookmarks ||= buildLibrary();
      views.bookmarks.update(state);
    } else if (panel === "prompt") {
      views.prompt ||= buildPrompt();
      views.prompt.update(state.prompt);
    } else if (panel === "context") {
      views.context ||= buildContext();
      views.context.update(state);
    } else if (panel === "command") {
      views.command ||= buildCommand();
      views.command.update(state);
    }
    for (const [key, view] of Object.entries(views)) view.node.hidden = key !== panel;
    if (panel === "context") views.context.place();
  };

  window.closeFranciumOverlay = () => {
    layer.hidden = true;
    for (const view of Object.values(views)) view.node.hidden = true;
    if (layout !== "sidebar") {
      sidebar.hidden = true;
      if (sidebarView) sidebarView.search.value = "";
    }
    $("shield-popover").hidden = true;
    $("more-menu").hidden = true;
  };
})();
