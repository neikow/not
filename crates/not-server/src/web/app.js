// Makes the owner's pages quicker; every form works without it too. Ticks, adds and undo post in
// the background, and the parts of the page marked data-live are swapped for what comes back.
(() => {
  const $ = (q, el = document) => el.querySelector(q), $$ = (q, el = document) => [...el.querySelectorAll(q)];
  const wait = ms => new Promise(done => setTimeout(done, ms));
  let queue = Promise.resolve(), pending = 0, leaving = false, askedAt = 0;

  const toast = text => {
    $$(".toast.note-it").forEach(t => t.remove());
    const t = document.createElement("div");
    t.className = "toast note-it"; t.role = "status";
    t.append(Object.assign(document.createElement("span"), { textContent: text }));
    document.body.append(t);
    setTimeout(() => t.remove(), 5000);
  };

  // What things on the page are, to follow them from before a change to after it.
  const movable = part => new Map($$("li,h2,details,.add,.empty", part).map(el =>
    [el.matches("li") ? $("a", el)?.getAttribute("href") || $("form", el)?.getAttribute("action") + ($("[name=index]", el)?.value ?? "") : el.tagName + (el.matches("h2") ? el.textContent : el.getAttribute("action") || ""), el]).filter(([k]) => k));

  // Lets what moved slide to its new place rather than jump there.
  const slide = (part, before) => {
    if (matchMedia("(prefers-reduced-motion:reduce)").matches) return;
    for (const [key, el] of movable(part)) {
      const now = el.getBoundingClientRect().top, was = before.get(key);
      if (was === undefined) el.animate([{ opacity: 0 }, { opacity: 1 }], 200);
      else if (was !== now) el.animate([{ transform: `translateY(${was - now}px)` }, { transform: "none" }], { duration: 220, easing: "cubic-bezier(.2,.8,.2,1)" });
    }
  };

  // The sidebar's lists only change their numbers while you're on the page: a tag whose last task
  // was just ticked stays until the next page, instead of pulling up what's under it.
  const count = (part, next) => {
    const fresh = new Map($$("a", next).map(a => [a.getAttribute("href"), a]));
    for (const a of $$("a", part)) {
      const to = fresh.get(a.getAttribute("href"));
      fresh.delete(a.getAttribute("href"));
      if (!to) $("b", a)?.remove();
      else if (a.innerHTML !== to.innerHTML) a.innerHTML = to.innerHTML;
    }
    part.append(...fresh.values());
  };

  // Puts the fresh parts in place, keeping what's being typed, focus and open sections.
  const swap = (html, url) => {
    const fresh = new DOMParser().parseFromString(html, "text/html");
    const parts = $$("[data-live]");
    if (parts.some(p => !$(`[data-live="${p.dataset.live}"]`, fresh))) return location.assign(url);
    for (const part of parts) {
      const next = $(`[data-live="${part.dataset.live}"]`, fresh);
      if (part.dataset.dirty || part.innerHTML === next.innerHTML) continue;
      if (part.dataset.live === "lists") { count(part, next); continue; }
      const before = new Map([...movable(part)].map(([k, el]) => [k, el.getBoundingClientRect().top]));
      const focus = part.contains(document.activeElement) && document.activeElement;
      const form = focus && focus.form?.getAttribute("action");
      const boxes = () => $$(".add input[name=text]", part);
      const typed = new Map(boxes().map(i => [i.form.getAttribute("action"), i.value])), open = !!$("details", part)?.open;
      // Rows that didn't change stay the same elements, so what's under the pointer keeps its state.
      const rows = new Map($$("li", part).map(li => [li.outerHTML, li]));
      $$("li", next).forEach(li => { const same = rows.get(li.outerHTML); if (same) { rows.delete(li.outerHTML); li.replaceWith(same); } });
      part.replaceChildren(...next.childNodes);
      boxes().forEach(i => { i.value = typed.get(i.form.getAttribute("action")) || i.value; });
      if (open) $("details", part)?.setAttribute("open", "");
      slide(part, before);
      if (form) {
        const named = $$("form", part).filter(f => f.getAttribute("action") === form)
          .flatMap(f => [...f.elements]).filter(el => el.name === focus.name && el.type !== "hidden");
        const to = named.find(el => el.value === focus.value) || named[0];
        to?.focus({ preventScroll: true });
        // A new field starts with the cursor before what's in it.
        if (to?.name === "text") to.setSelectionRange(to.value.length, to.value.length);
      }
    }
    chips();
  };

  const load = async (url, options) => {
    const r = await fetch(url, options);
    if (new URL(r.url).pathname === "/login") return location.assign("/login");
    if (!r.ok) throw new Error(r.status);
    return { html: await r.text(), url: r.url };
  };

  addEventListener("submit", e => {
    const form = e.target;
    if (form.matches(".edit")) { leaving = true; return; }
    if (!form.matches("[data-quick]")) return;
    e.preventDefault();
    const body = new URLSearchParams(new FormData(form));
    if (e.submitter?.name) body.set(e.submitter.name, e.submitter.value);
    const input = $("input[name=text]", form), text = input?.value;
    const check = $(".check", form) || (form.id ? $(`.check[form="${form.id}"]`) : null);
    const was = check?.classList.contains("on"), look = check?.className, part = check?.style.getPropertyValue("--p");
    // Not the second half of a double click, nor a held key.
    if ($("[name=confirm]", form) && Date.now() - askedAt < 400) return;
    // A repository may have to be confirmed first, so that text stays until it's known.
    const hold = input && (/(^|\s)@\S+\/\S/.test(text) || !!$("[name=in_repo]:checked", form));
    if (input) { if (!text.trim() || input.readOnly) return; if (hold) input.readOnly = true; else input.value = ""; }
    if (check?.dataset.next) {
      // A habit: one step further, which isn't always done.
      const to = +check.dataset.next;
      check.classList.toggle("on", to >= 100);
      check.classList.toggle("part", to > 0 && to < 100);
      check.style.setProperty("--p", to + "%");
    } else if (check) { check.classList.toggle("on"); if (!was) check.closest("li:not(.sets li)")?.classList.add("leaving"); }
    pending++;
    queue = queue.then(async () => {
      try {
        // Long enough to see the tick land before its row goes.
        const [page] = await Promise.all([load(form.action, { method: "POST", body }), wait(check ? 320 : 0)]);
        // With more on the way, the last answer has it all.
        if (hold && page) { input.readOnly = false; if (!new URL(page.url).searchParams.has("ask")) input.value = ""; else askedAt = Date.now(); }
        if (page && --pending === 0) { history.replaceState(null, "", page.url); swap(page.html, page.url); }
      } catch {
        pending = Math.max(0, pending - 1);
        if (input) { input.readOnly = false; input.value ||= text; }
        if (check) { check.className = look; check.style.setProperty("--p", part); check.closest("li")?.classList.remove("leaving"); }
        toast("Couldn't save that. Check your connection and try again.");
      }
    });
  });

  // Back to a page left open: what changed on other devices meanwhile.
  let hiddenAt = 0;
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) { hiddenAt = Date.now(); return; }
    if (Date.now() - hiddenAt < 5000 || pending || $("div.error") || !$("[data-live]")) return;
    load(location.href).then(page => page && !pending && swap(page.html, page.url), () => {});
  });

  // A task's form: choices to tap that fill in its fields.
  const field = name => $(`.edit [name="${name}"]`);
  const tags = () => (field("tags")?.value || "").split(/[\s,]+/).filter(Boolean).map(t => "#" + t.replace(/^#+/, "").toLowerCase());
  const chips = () => {
    $$("[data-set]").forEach(b => b.setAttribute("aria-pressed", String(field(b.dataset.set).value.toLowerCase() === b.dataset.value.toLowerCase() && !(b.dataset.set === "start" && field("someday").checked))));
    $$("[data-tag]").forEach(b => b.setAttribute("aria-pressed", String(tags().includes(b.dataset.tag))));
  };
  const dirty = () => { const form = $(".edit"); if (form) form.dataset.dirty = "1"; chips(); preview(); };

  // A smart list's form: how many tasks it shows and the name it would get, while picking.
  let asked = 0;
  const preview = async () => {
    const form = $(".edit"), line = $("[data-says]"), mine = ++asked;
    if (!line) return;
    await wait(150);
    if (mine !== asked) return;
    try {
      const r = await fetch("/lists/preview", { method: "POST", body: new URLSearchParams(new FormData(form)) });
      const to = await r.json();
      if (mine !== asked) return;
      line.textContent = to.says;
      field("title").placeholder = to.title || "Name";
      $("[data-repos]")?.replaceChildren(...to.repos.map(repo => {
        const b = Object.assign(document.createElement("button"), { type: "button", className: "chip", textContent: "@" + repo.name });
        b.dataset.query = repo.query;
        return b;
      }));
    } catch { /* Saving says what's wrong. */ }
  };
  // What was to be published changed: it takes two presses again.
  const unask = form => {
    if (!$("[name=confirm]", form)) return;
    $$("[name=confirm],.public", form).forEach(el => el.remove());
    const button = $("button", form);
    button.className = "";
    button.setAttribute("aria-label", "Add");
    button.innerHTML = '<svg class="icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 5v14M5 12h14"/></svg>';
    const url = new URL(location.href);
    ["ask", "off"].forEach(k => url.searchParams.delete(k));
    history.replaceState(null, "", url);
  };
  // Offers the repositories that finish an `@` at the end.
  const offer = input => {
    const list = input.list, at = /(^|\s)@\S*$/.exec(input.value);
    if (!list?.dataset.repos) return;
    const before = at ? input.value.slice(0, at.index + at[1].length) : "";
    list.replaceChildren(...(at ? list.dataset.repos.split(" ") : []).map(r => Object.assign(document.createElement("option"), { value: `${before}@${r} ` })));
  };
  addEventListener("input", e => {
    const add = e.target.closest?.(".add");
    if (add) { unask(add); if (e.target.name === "text") offer(e.target); return; }
    if (!e.target.form?.matches(".edit")) return;
    const { name, value, checked } = e.target;
    if (name === "someday" && checked) field("start").value = field("time").value = "";
    // "No tag" and tags rule each other out.
    if (name === "untagged" && checked) $$(".edit [name=tag]").forEach(t => { t.checked = false; });
    if (name === "tag" && checked) field("untagged").checked = false;
    if ((name === "start" || name === "time") && value) field("someday").checked = false;
    dirty();
  });
  addEventListener("click", e => {
    const b = e.target.closest?.("[data-set],[data-tag],[data-query]");
    if (!b) return;
    if (b.dataset.query) {
      field("query").value = b.dataset.query + " ";
      field("query").focus();
      return dirty();
    }
    if (b.dataset.tag) {
      const now = tags(), tag = b.dataset.tag;
      field("tags").value = (now.includes(tag) ? now.filter(t => t !== tag) : [...now, tag]).join(" ");
    } else {
      const input = field(b.dataset.set);
      input.value = b.dataset.value;
      if (b.dataset.set === "start") {
        field("someday").checked = false;
        if (!b.dataset.value) field("time").value = "";
      }
    }
    dirty();
  });
  addEventListener("beforeunload", e => { if ($(".edit")?.dataset.dirty && !leaving) e.preventDefault(); });

  addEventListener("keydown", e => {
    const typing = e.target.matches?.("input,textarea,select");
    const edit = e.target.form?.matches(".edit") && e.target.form;
    if (e.key === "Enter" && edit && (e.metaKey || e.ctrlKey || e.target.name === "title")) { e.preventDefault(); edit.requestSubmit(); }
    else if (e.key === "Escape" && typing) e.target.blur();
    if (typing || e.metaKey || e.ctrlKey || e.altKey) return;
    const to = e.key === "/" ? $(".search input") : e.key === "n" ? $(".add input[aria-keyshortcuts=n]") : null;
    if (to) { e.preventDefault(); to.focus(); return; }
    const link = /^[a-z]$/.test(e.key) && $(`:is(a,button)[aria-keyshortcuts="${e.key}"]`);
    if (link) { e.preventDefault(); link.click(); }
  });

  // Where the stylesheet can't size a text box to its words.
  if (!CSS.supports("field-sizing", "content")) {
    const fit = t => { t.style.height = "auto"; t.style.height = t.scrollHeight + "px"; };
    const all = () => $$(".edit textarea").forEach(fit);
    addEventListener("input", e => e.target.matches?.(".edit textarea") && fit(e.target));
    addEventListener("resize", all);
    all();
  }

  const current = $(".lists [aria-current]"), strip = $(".lists");
  if (current) strip.scrollLeft = current.offsetLeft - strip.offsetLeft - 16;
  if ($("div.error") && $(".edit")) $(".edit").dataset.dirty = "1";
  chips();
})();
