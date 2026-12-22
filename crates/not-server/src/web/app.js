// Makes the owner's pages quicker; every form works without it too. Ticks, adds and undo post in
// the background, and the parts of the page marked data-live are swapped for what comes back.
(() => {
  const $ = (q, el = document) => el.querySelector(q), $$ = (q, el = document) => [...el.querySelectorAll(q)];
  const wait = ms => new Promise(done => setTimeout(done, ms));
  let queue = Promise.resolve(), pending = 0, leaving = false;

  const toast = text => {
    $$(".toast.note-it").forEach(t => t.remove());
    const t = document.createElement("div");
    t.className = "toast note-it"; t.role = "status";
    t.append(Object.assign(document.createElement("span"), { textContent: text }));
    document.body.append(t);
    setTimeout(() => t.remove(), 5000);
  };

  // Puts the fresh parts in place, keeping what's being typed, focus and open sections.
  const swap = (html, url) => {
    const fresh = new DOMParser().parseFromString(html, "text/html");
    const parts = $$("[data-live]");
    if (parts.some(p => !$(`[data-live="${p.dataset.live}"]`, fresh))) return location.assign(url);
    for (const part of parts) {
      const next = $(`[data-live="${part.dataset.live}"]`, fresh);
      if (part.dataset.dirty || part.innerHTML === next.innerHTML) continue;
      const focus = part.contains(document.activeElement) && document.activeElement;
      const form = focus && focus.form?.getAttribute("action"), name = focus && focus.name;
      const typed = $(".add input[name=text]", part)?.value, open = !!$("details", part)?.open;
      part.innerHTML = next.innerHTML;
      const add = $(".add input[name=text]", part);
      if (add && typed) add.value = typed;
      if (open) $("details", part)?.setAttribute("open", "");
      if (form) {
        const same = $$("form", part).find(f => f.getAttribute("action") === form);
        (name ? same?.elements[name] : $("button", same))?.focus({ preventScroll: true });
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
    const input = $("input[name=text]", form), text = input?.value;
    const check = $(".check", form) || (form.id ? $(`.check[form="${form.id}"]`) : null);
    const was = check?.classList.contains("on");
    if (input) { if (!text.trim()) return; input.value = ""; }
    if (check) { check.classList.toggle("on"); if (!was) check.closest("li")?.classList.add("leaving"); }
    pending++;
    queue = queue.then(async () => {
      try {
        // Long enough to see the tick land before its row goes.
        const [page] = await Promise.all([load(form.action, { method: "POST", body }), wait(check ? 320 : 0)]);
        // With more on the way, the last answer has it all.
        if (page && --pending === 0) { history.replaceState(null, "", page.url); swap(page.html, page.url); }
      } catch {
        pending = Math.max(0, pending - 1);
        if (input && !input.value) input.value = text;
        if (check) { check.classList.toggle("on", was); check.closest("li")?.classList.remove("leaving"); }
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

  // The task's form: choices to tap that fill in its fields.
  const field = name => $(`.edit [name="${name}"]`);
  const tags = () => (field("tags")?.value || "").split(/[\s,]+/).filter(Boolean).map(t => "#" + t.replace(/^#+/, "").toLowerCase());
  const chips = () => {
    $$("[data-set]").forEach(b => b.setAttribute("aria-pressed", String(!!b.dataset.value && field(b.dataset.set).value.toLowerCase() === b.dataset.value.toLowerCase())));
    $$("[data-tag]").forEach(b => b.setAttribute("aria-pressed", String(tags().includes(b.dataset.tag))));
  };
  const dirty = () => { const form = $(".edit"); if (form) form.dataset.dirty = "1"; chips(); };
  addEventListener("input", e => {
    if (!e.target.form?.matches(".edit")) return;
    const { name, value, checked } = e.target;
    if (name === "someday" && checked) field("start").value = field("time").value = "";
    if ((name === "start" || name === "time") && value) field("someday").checked = false;
    dirty();
  });
  addEventListener("click", e => {
    const b = e.target.closest?.("[data-set],[data-tag]");
    if (!b) return;
    if (b.dataset.tag) {
      const now = tags(), tag = b.dataset.tag;
      field("tags").value = (now.includes(tag) ? now.filter(t => t !== tag) : [...now, tag]).join(" ");
    } else {
      const input = field(b.dataset.set);
      input.value = b.dataset.value;
      if (b.dataset.set === "start") {
        if (b.dataset.value) field("someday").checked = false; else field("time").value = "";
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
    const to = e.key === "/" ? $(".search input") : e.key === "n" ? $(".add input[name=text]") : null;
    if (to) { e.preventDefault(); to.focus(); }
  });

  const current = $(".lists [aria-current]"), strip = $(".lists");
  if (current) strip.scrollLeft = current.offsetLeft - strip.offsetLeft - 16;
  if ($("div.error") && $(".edit")) $(".edit").dataset.dirty = "1";
  chips();
})();
