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
    try {
      return new URL(url).host || url;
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
  const ROWS = [
    ["block_ads_trackers", "Block ads and trackers",
      "Best-effort local rules; page scripts can bypass them"],
    ["hide_cookie_banners", "Hide cookie banners", "Hide common consent popups automatically"],
    ["fingerprint_noise", "Fingerprint noise", "Subtle canvas, audio and hardware API noise"],
    ["glass_ui", "Glass UI", "Frosted, translucent toolbar and panels"],
    ["layout_mode", "Layout mode", "Where tabs and browser controls live",
      [["topbar", "Top bar"], ["sidebar", "Vertical sidebar"], ["rail", "Slim rail"]]],
    ["vertical_tabs", "Vertical tabs", "Dock the tab and workspace sidebar"],
    ["tab_hibernate_minutes", "Hibernate background tabs", "Release memory held by idle tabs",
      [["5", "After 5 minutes"], ["15", "After 15 minutes"], ["30", "After 30 minutes"],
        ["0", "Never"]]],
    ["strict_https", "Strict HTTPS", "Block insecure HTTP instead of upgrading it"]
  ];

  const buildSettings = () => {
    const node = card("settings", "Settings");
    const body = el("div", "card-body");
    const controls = {};
    for (const [key, label, help, options] of ROWS) {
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
      body.append(row);
    }
    const foot = el("footer", "card-foot");
    foot.append(el("span", "", "Saved automatically · Rules run locally"),
      button("link", "", "Reset defaults", () => {
        for (const [key, value] of Object.entries(DEFAULTS)) send("set-setting", { key, value });
      }));
    node.append(body, foot);
    return {
      node,
      update: settings => {
        for (const [key, apply] of Object.entries(controls)) apply(settings[key]);
      }
    };
  };

  window.showFranciumSettings = settings => {
    views.settings ||= buildSettings();
    views.settings.update(settings);
    showCard("settings");
  };

  // ---- Downloads ----------------------------------------------------------
  const buildDownloads = () => {
    const node = card("downloads", "Downloads");
    const list = el("div", "card-body list");
    const foot = el("footer", "card-foot");
    const clear = button("button", "", "Clear list", () => send("downloads-clear"));
    foot.append(button("button", "folder", "Open Downloads folder",
      () => send("download-open-folder", { path: null })), clear);
    node.append(list, foot);
    return {
      node,
      update: items => {
        clear.disabled = !items.length;
        if (!changed(list, items)) return;
        list.replaceChildren();
        if (!items.length) {
          list.append(el("p", "empty", "No downloads yet"));
          return;
        }
        for (const download of items) {
          const row = el("div", "row");
          const copy = el("div", "row-copy");
          copy.append(el("span", "row-title", download.filename),
            el("span", "row-sub", `${download.status} · ${host(download.url)}`));
          row.append(icon("file"), copy);
          if (download.path) {
            row.append(button("tool small", "folder", "",
              () => send("download-open-folder", { path: download.path }), "Show in folder"));
          }
          row.append(button("tool small", "close", "",
            () => send("download-remove", { url: download.url }), "Remove from list"));
          list.append(row);
        }
      }
    };
  };

  window.showFranciumDownloads = items => {
    views.downloads ||= buildDownloads();
    views.downloads.update(items || []);
    showCard("downloads");
  };

  // ---- Sidebar ------------------------------------------------------------
  let sidebarView = null;
  const buildSidebar = () => {
    let state = null;
    const nav = el("div", "side-nav");
    for (const [cmd, iconName, tip] of [["back", "back", "Back"], ["forward", "forward", "Forward"],
      ["reload", "reload", "Reload"], ["home", "home", "Home"]]) {
      const item = button("tool", iconName, "", () => send(cmd), tip);
      item.dataset.nav = cmd;
      nav.append(item);
    }

    const searchBox = el("label", "side-search");
    const search = input("", "Search tabs");
    search.id = "tab-search";
    searchBox.append(icon("search"), search, el("kbd", "", "Ctrl+K"));

    const shieldKpi = el("div", "kpi");
    const shieldDot = el("i", "dot");
    const shieldValue = el("strong");
    shieldKpi.append(shieldDot, el("span", "", "Shield"), shieldValue);
    const idleKpi = el("div", "kpi");
    const idleValue = el("strong");
    idleKpi.append(icon("moon"), el("span", "", "Idle / Hibernated"), idleValue);

    const quick = el("div", "quick");
    for (const [cmd, iconName, tip] of [["shield-open", "shield", "Shield"],
      ["sleep-others", "broom", "Clean up idle tabs"], ["new", "plus", "New tab"]]) {
      const item = button("quick-card", iconName, "", () => send(cmd), tip);
      item.dataset.quick = cmd;
      item.append(el("i", "dot"));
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
    foot.append(button("side-settings", "gear", "Settings", () => send("settings")));
    sidebar.append(nav, searchBox, shieldKpi, idleKpi, quick, section, creator, list, foot);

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
        const open = button("workspace-open", "layers", workspace,
          () => send("workspace-switch", { name: workspace }));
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
        shieldDot.classList.toggle("paused", !next.shield_active);
        shieldValue.textContent = next.shield_active ? `${blocked} blocked` : "Paused";
        const idle = next.tabs.filter(tab => tab.dimmed && !tab.hibernated).length;
        idleValue.textContent = `${idle} / ${next.tabs.filter(tab => tab.hibernated).length}`;
        nav.querySelector('[data-nav="back"]').disabled = !next.can_back;
        nav.querySelector('[data-nav="forward"]').disabled = !next.can_forward;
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

  // ---- Command card (slim rail has no address bar) ------------------------
  let findMode = false;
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
      if (event.key !== "Enter" || !field.value.trim()) return;
      if (findMode) emit("find", { value: field.value, backward: event.shiftKey });
      else emit("navigate", { value: field.value });
    });
    return {
      node,
      field,
      update: next => {
        nav.back.disabled = !next.can_back;
        nav.forward.disabled = !next.can_forward;
        if (node.hidden) {
          findMode = false;
          field.placeholder = "Search the web or type an address / !bang";
          field.value = next.url || "";
        }
      }
    };
  };
  window.franciumFocusCommand = find => {
    const view = views.command;
    if (!view) return;
    findMode = Boolean(find);
    view.field.placeholder = findMode ? "Find in page, then press Enter"
      : "Search the web or type an address / !bang";
    if (findMode) view.field.value = "";
    view.field.focus();
    view.field.select();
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
