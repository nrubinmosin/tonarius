"use strict";
// One question page (docs/adr/0057-question-page-window.md). Everything the
// agent wrote is set as text and never as markup; the document's policy runs
// no other script than this one.
//
// What the person gives is saved as they give it, one save at a time. `edits`
// counts what they changed and `kept` says how far that is saved, so "saved" is
// said of nothing that Tonarius did not answer for.
//
// Once a request gets no answer, Tonarius may be gone, and its port another
// program's. So no answers of the person's leave the page from then on until
// Tonarius has answered a `/look`, which has none of them in it (`away`). What
// Tonarius would not say so is no answer of its own either (`own`).
(() => {
  const $ = (id) => document.getElementById(id);
  const TYPED = 400, SAVE_WAIT = 30000, LOOK_WAIT = 40000;
  // Longer than a ticket is good and a page may then take to be read (pages.rs).
  const CLAIM_WAIT = 150000;

  let secret = "", page = null, now = null, over = "";
  let edits = 0, kept = 0, count = 0, saving = false, sending = false, trouble = "", timer = 0, closed = "";
  // The last send did not get through, and the revision that was sent before it.
  let unsent = false, before = 0;
  let away = false, looking = new AbortController();
  const items = [];

  const el = (tag, className, text) => {
    const it = document.createElement(tag);
    if (className) it.className = className;
    if (text !== undefined) it.textContent = text;
    return it;
  };
  // The agent's words, in the page's language, each in the direction it reads.
  const theirs = (tag, className, text) => {
    const it = el(tag, className, text);
    it.lang = page.language;
    it.dir = "auto";
    return it;
  };
  // Tonarius's own.
  const ours = (tag, className, text) => {
    const it = el(tag, className, text);
    it.lang = "en";
    it.dir = "ltr";
    return it;
  };
  const many = (n, one, more) => `${n} ${n === 1 ? one : more}`;

  // Whether that is how Tonarius answers (serve.rs). Another program at its port
  // says the same numbers and means nothing by them.
  const own = (status, kind, value) => {
    if (status === 200) return value !== null && typeof value === "object";
    if (status === 410) return value !== null && Object.hasOwn(OVER, value.over);
    if (status === 422) return value !== null && typeof value.why === "string";
    return kind === "text/plain" && value === "";
  };

  // The status is 0 where no answer of Tonarius's came.
  const post = async (path, body, wait, stop) => {
    try {
      const reply = await fetch(path, {
        method: "POST", credentials: "omit", cache: "no-store", redirect: "error", referrerPolicy: "no-referrer",
        headers: { "content-type": "application/json", "x-tonarius-page": secret },
        body: JSON.stringify(body), signal: AbortSignal.any([AbortSignal.timeout(wait), ...(stop ? [stop] : [])]),
      });
      const kind = reply.headers.get("content-type") || "";
      const value = kind === "application/json" ? await reply.json() : kind === "image/png" ? await reply.blob() : await reply.text();
      if (own(reply.status, kind, value)) return { status: reply.status, value };
    } catch {
      // As one that is not Tonarius's.
    }
    return { status: 0, value: null };
  };
  const pause = (ms) => new Promise((done) => setTimeout(done, ms));

  // ---- The page itself.

  const answerOf = (it) => {
    const option = it.radios.find((radio) => radio.checked);
    return { item: it.id, option: option ? option.value : null, words: it.words.value };
  };
  const answered = (it) => {
    const { option, words } = answerOf(it);
    return option !== null || words.trim() !== "";
  };
  const answers = () => items.filter(answered).map(answerOf);

  const goTo = (target, focus) => {
    target.scrollIntoView({ block: "start" });
    focus.focus({ preventScroll: true });
  };
  const goToItem = (it) => goTo(it.card, it.radios.find((radio) => radio.checked) || it.radios[0] || it.words);

  const picture = (wanted) => {
    const figure = el("figure");
    const caption = theirs("figcaption", "", wanted.caption);
    if (wanted.at === null) {
      figure.append(ours("small", "", "This picture could not be read."), caption);
      return figure;
    }
    const image = el("img");
    [image.width, image.height, image.alt] = [wanted.width, wanted.height, wanted.caption];
    image.lang = page.language;
    caption.ariaHidden = "true";
    if (wanted.width > 430) {
      const size = el("button");
      size.type = "button";
      size.ariaExpanded = "false";
      size.append(image);
      size.addEventListener("click", () => { size.ariaExpanded = String(figure.classList.toggle("large")); });
      figure.append(size, caption);
    } else {
      figure.append(image, caption);
    }
    post("/picture", { at: wanted.at }, SAVE_WAIT).then(({ status, value }) => {
      if (status === 200 && value instanceof Blob) image.src = URL.createObjectURL(value);
    });
    return figure;
  };

  const card = (item, name) => {
    const it = { id: item.id, radios: [], card: el("article", "card") };
    const field = el("fieldset");
    const [line, ...rest] = item.question.split("\n");
    const title = theirs("h3", "", line);
    title.id = `${name}-title`;
    it.line = line;
    it.open = ours("span", "state", "Unanswered");
    it.clear = ours("button", "link", "Clear");
    it.clear.type = "button";
    it.clear.setAttribute("aria-describedby", title.id);
    const head = el("div", "spread");
    head.append(title, it.open, it.clear);
    field.append(head);
    field.setAttribute("aria-labelledby", title.id);
    const more = rest.join("\n").trim();
    if (more) {
      const text = theirs("p", "more", more);
      text.id = `${name}-more`;
      field.setAttribute("aria-describedby", text.id);
      field.append(text);
    }
    item.pictures.forEach((wanted) => field.append(picture(wanted)));
    const advice = item.recommendation;
    if (advice && advice.option === null) {
      const text = el("p", "advice");
      text.append(ours("span", "tag", "Recommended"), " ", theirs("span", "", advice.why));
      field.append(text);
    }
    if (item.options.length) {
      const options = el("div", "options");
      item.options.forEach((option) => {
        const label = el("label", "option"), radio = el("input"), text = el("span");
        [radio.type, radio.name, radio.value] = ["radio", name, option.id];
        text.append(theirs("span", "", option.label));
        if (advice && advice.option === option.id) {
          text.append(" ", ours("span", "tag", "Recommended"));
          if (advice.why) text.append(theirs("small", "", advice.why));
        }
        label.append(radio, text);
        options.append(label);
        it.radios.push(radio);
        radio.addEventListener("change", () => changed(0));
      });
      field.append(options);
    }
    const words = el("label", "words");
    const label = ours("span", "", item.options.length ? "Comment (optional)" : "Your answer");
    label.id = `${name}-label`;
    it.words = el("textarea");
    it.words.rows = item.options.length ? 1 : 3;
    it.words.lang = page.language;
    it.words.dir = "auto";
    it.words.spellcheck = false;
    it.words.autocomplete = "off";
    it.words.setAttribute("writingsuggestions", "false");
    it.words.setAttribute("aria-labelledby", `${label.id} ${title.id}`);
    it.words.addEventListener("input", () => changed(TYPED));
    it.words.addEventListener("blur", () => { if (kept < edits) save(); });
    words.append(label, it.words);
    field.append(words);
    it.clear.addEventListener("click", () => {
      it.radios.forEach((radio) => { radio.checked = false; });
      changed(0);
      it.radios[0].focus();
    });
    it.card.append(field);
    const given = page.answers.find((answer) => answer.item === item.id);
    if (given) {
      it.radios.forEach((radio) => { radio.checked = radio.value === given.option; });
      it.words.value = given.words;
    }
    return it;
  };

  const parts = [];
  const build = () => {
    let direction = "ltr";
    try {
      const locale = new Intl.Locale(page.language);
      direction = (locale.getTextInfo ? locale.getTextInfo() : locale.textInfo).direction;
    } catch { /* A language the browser does not know reads from the left. */ }
    $("layout").dir = direction;
    for (const [id, text] of [["title", page.title], ["save", page.saveLabel], ["send", page.sendLabel]]) {
      [$(id).textContent, $(id).lang, $(id).dir] = [text, page.language, "auto"];
    }
    const say = (id, what) => { [$(id).title, $(id).ariaDescription] = [what, what]; };
    say("save", "Saves your answers on this PC. Nothing is sent.");
    say("send", "Saves your answers and sends them to the chat named below.");
    page.sections.forEach((section, at) => {
      const part = el("section", "part"), head = el("div", "spread");
      const title = theirs("h2", "", section.title), done = ours("small");
      title.id = `s${at}`;
      title.tabIndex = -1;
      part.setAttribute("aria-labelledby", title.id);
      head.append(title, done);
      part.append(head);
      const own = section.items.map((item, n) => card(item, `s${at}-${n}`));
      part.append(...own.map((it) => it.card));
      items.push(...own);
      $("sections").append(part);
      const to = el("button", "link to"), score = ours("span", "count");
      to.type = "button";
      to.append(theirs("span", "", section.title), score);
      to.addEventListener("click", () => goTo(part, title));
      $("index").append(to);
      parts.push({ own, done, score });
    });
    const list = el("div", "list");
    list.id = "open";
    $("index").append(list);
  };

  // ---- What it says.

  const alertOf = ({ kind, head, text, acts, close }) => {
    const box = ours("div", `alert ${kind}`), words = el("div");
    const sign = el("span", "sign", kind === "good" ? "✓" : kind === "info" ? "i" : "!");
    sign.ariaHidden = "true";
    words.append(el("strong", "", head));
    if (text) words.append(el("p", "", text));
    if (acts) {
      const row = el("div", "acts");
      acts.forEach(([label, act]) => {
        const button = el("button", "btn", label);
        button.type = "button";
        button.addEventListener("click", act);
        row.append(button);
      });
      words.append(row);
    }
    box.append(sign, words);
    if (close) {
      const button = el("button", "close", "×");
      button.type = "button";
      button.ariaLabel = "Close this message";
      button.addEventListener("click", close);
      box.append(button);
    }
    return box;
  };

  const OVER = {
    elsewhere: ["This page is open in another window", "Go on there. What was saved here is there too."],
    changed: ["The answers were changed elsewhere", "Nothing more is saved here. Open the page again from Tonarius to see them."],
    gone: ["This page is not there any more", "It was removed in Tonarius, or cannot be read."],
    closed: ["Tonarius was closed", "Your saved answers are kept. Start Tonarius and open the page again from there."],
    left: ["This page is no longer connected to Tonarius", "Your saved answers are kept. Open the page again from Tonarius."],
  };

  const alerts = () => {
    const list = [];
    if (over) {
      const [head, text] = OVER[over];
      const lost = kept < edits ? " Your last changes here are NOT saved: copy them before you close this window." : "";
      // A send that no answer came to, or the answer that the page is over.
      const maybe = sending || unsent ? " Your answers may not have been sent: look into the chat before you send them again." : "";
      return [{ kind: lost || maybe ? "bad" : "warn", head, text: text + maybe + lost }];
    }
    if (away) {
      const lost = kept < edits ? " Your last changes are not saved yet." : "";
      return [{ kind: "bad", head: "Tonarius does not answer", text: `Nothing is saved or sent until it does. What you wrote stays here.${lost}` }];
    }
    if (trouble) list.push({ kind: "bad", head: "Your last changes are not saved", text: trouble });
    if (now.place.listed === false) {
      list.push({ kind: "warn", head: "This chat is not in the list any more", text: "Your answers are saved and can be copied here." });
    }
    if (now.sending) {
      // Of the send that is shown, whatever there is by then.
      const about = { send: now.sending.send };
      const word = (path) => () => post(path, about, SAVE_WAIT).then(({ status, value }) => {
        if (status === 200 && fits(value)) heard(value);
        else if (status === 410) end(value.over);
        else lost();
      });
      const acts = now.sending.may === "takeBack" ? [["Take back", word("/take-back")]]
        : now.sending.may === "settle" ? [["They arrived", word("/arrived")], ["They did not arrive", word("/not-arrived")]] : null;
      const head = now.sending.rests ? "Did your answers arrive?"
        : now.sending.ended === "not" ? "Your answers were not sent"
        : now.sending.ended === "sent" ? `Answers sent to ${now.place.name}` : `Sending your answers to ${now.place.name}`;
      list.push({ kind: now.sending.rests ? "warn" : "info", head, text: now.sending.words, acts });
    } else if (unsent && !trouble) {
      // While there is trouble with saving, that comes first.
      const close = () => { [unsent, closed] = [false, JSON.stringify(now.said)]; render(); };
      const text = kept < edits ? "They are being saved." : "Your answers are saved.";
      list.push({ kind: "bad", head: "Your answers were not sent", text, acts: [["Send again", send]], close });
    } else if (now.said && closed !== JSON.stringify(now.said)) {
      const close = () => { closed = JSON.stringify(now.said); render(); };
      if (now.said.how === "sent") {
        const { count: sent, items: all } = now.sent;
        const text = sent === null ? "" : `${many(sent, "answer was", "answers were")} sent.`
          + (all > sent ? ` ${many(all - sent, "question is", "questions are")} still open.` : "");
        if (now.revision === now.sent.revision) list.push({ kind: "good", head: `Answers sent to ${now.place.name}`, text, close });
      } else if (now.said.how === "takenBack") {
        list.push({ kind: "info", head: "Taken back", text: "Nothing was sent. Your answers are saved.", close });
      } else {
        list.push({ kind: "bad", head: "Answers saved. Could not send them.", text: now.said.why, acts: [["Try again", send]], close });
      }
    }
    if (page.recovered) {
      const close = () => { page.recovered = false; render(); };
      list.push({ kind: "warn", head: "Your newest answers could not be read", text: "These are the ones saved before them.", close });
    }
    return list;
  };

  let shown = "";
  const render = () => {
    document.documentElement.dataset.theme = now.theme;
    const { name, account, environment, listed, up, gone } = now.place;
    $("chat").textContent = listed ? name : listed === null ? "cannot be read now" : "not in the list any more";
    $("account").textContent = account || "unknown";
    $("environment").textContent = environment || (gone ? "removed" : "unknown");
    $("inside").hidden = environment === null;
    $("goes").hidden = !listed;
    $("goes").textContent = up ? "Answers go to this chat." : "Not connected now: answers are saved, and can be sent once it is back.";

    const open = items.filter((it) => !answered(it));
    const done = items.length - open.length;
    $("answered").textContent = `${done} of ${items.length} answered`;
    [$("meter").max, $("meter").value] = [items.length, done];
    $("next").hidden = !open.length;
    items.forEach((it) => {
      it.open.hidden = answered(it);
      it.clear.hidden = over !== "" || !it.radios.some((radio) => radio.checked);
    });
    parts.forEach(({ own, done: words, score }) => {
      const n = own.filter(answered).length;
      words.textContent = `${n} of ${own.length} answered`;
      score.textContent = `${n} / ${own.length}`;
    });
    const list = $("open");
    const names = open.map((it) => it.id).join(" ");
    if (list.dataset.names !== names) {
      list.dataset.names = names;
      list.replaceChildren(...(open.length ? [ours("h2", "", "Unanswered")] : []), ...open.map((it) => {
        const to = theirs("button", "link open", it.line);
        to.type = "button";
        to.addEventListener("click", () => goToItem(it));
        return to;
      }));
    }

    const isSent = now.sent !== null && now.sent.revision === now.revision && kept === edits;
    $("save").disabled = over !== "";
    $("send").disabled = over !== "" || away || sending || now.sending !== null || isSent || (!done && now.sent === null);
    const state = over ? "Nothing more is saved here" : trouble || (away && kept < edits) ? "Not saved" : kept < edits ? "Saving…" : `${many(done, "answer", "answers")} saved`;
    const sent = now.sent === null ? "" : isSent ? " · sent" : " · changed since they were sent";
    $("foot").textContent = `${state} · ${open.length} unanswered${sent}`;

    const news = alerts(), same = JSON.stringify([news, now.sending && now.sending.may]);
    if (same !== shown) {
      shown = same;
      const inside = $("news").contains(document.activeElement);
      $("news").replaceChildren(...news.map(alertOf));
      // A button that is gone takes the keyboard with it, back to the top.
      if (inside) ($("news").querySelector("button") || $("send")).focus({ preventScroll: true });
    }
  };

  const end = (why) => {
    if (over) return;
    over = why;
    clearTimeout(timer);
    items.forEach((it) => {
      it.words.readOnly = true;
      it.radios.forEach((radio) => { radio.disabled = true; });
    });
    render();
  };

  // ---- Saving and sending.

  const heard = (value) => {
    if (now && value.seq < now.seq) return;
    now = value;
    // It got through after all.
    if (now.sending || (now.sent && now.sent.revision > before)) unsent = false;
    if (now.over) end(now.over);
    render();
  };

  const changed = (wait) => {
    edits += 1;
    clearTimeout(timer);
    timer = setTimeout(save, wait);
    render();
  };

  // What does not fit is tried again once it is changed, and not before.
  const unfit = (reply) => reply.status === 422 || reply.status === 413;

  // Nothing with the person's answers in it goes out from here on, until a look
  // is answered: one is made at once.
  const lost = () => {
    if (away || over) return;
    away = true;
    clearTimeout(timer);
    looking.abort();
    render();
  };
  const found = () => {
    if (!away) return;
    away = false;
    // Not at once, for one that answers looks alone.
    if (kept < edits) timer = setTimeout(save, 1000);
  };

  // Whether that is Tonarius's word on the page.
  const fits = (value) => Number.isInteger(value?.seq) && Boolean(value.place)
    && (value.over === null || Object.hasOwn(OVER, value.over));

  // What came of a request that had the answers in it, `upto` the edits in it.
  const settle = ({ status, value }, upto) => {
    const done = status === 200 && fits(value);
    if (done) {
      [kept, trouble] = [Math.max(kept, upto), ""];
      heard(value);
    } else if (status === 410) {
      end(value.over);
    } else if (status === 403) {
      end("left");
    } else if (status === 413) {
      trouble = "Your answers are too long together. Shorten them.";
    } else if (status === 422) {
      trouble = `${value.why}.`.replace(/^./, (c) => c.toUpperCase());
    } else if (status === 507) {
      trouble = "Tonarius could not write them to the drive. It tries again by itself.";
    } else {
      lost();
    }
    // All was saved before.
    if (kept === edits) trouble = "";
    render();
    return done;
  };

  const save = async () => {
    clearTimeout(timer);
    if (saving || sending || over || away || kept === edits) return;
    saving = true;
    const upto = edits;
    const reply = await post("/save", { n: ++count, answers: answers() }, SAVE_WAIT);
    saving = false;
    const done = settle(reply, upto);
    if (over || away) return;
    if (kept < edits && !unfit(reply)) timer = setTimeout(save, done ? 0 : 3000);
    else if (unfit(reply) && upto < edits) timer = setTimeout(save, 0);
  };

  // Sends what the page shows at this press, to whom it shows. What is changed
  // while that is on its way is saved after it, and is not in it.
  const send = async () => {
    if (sending || over || away) return;
    sending = true;
    const upto = edits, { name, account } = now.place, given = answers();
    [closed, unsent, before] = ["", false, now.sent ? now.sent.revision : 0];
    render();
    while (saving) await pause(50);
    clearTimeout(timer);
    let done = false, again = 3000;
    if (!over && !away) {
      const reply = await post("/send", { n: ++count, answers: given, name, account }, SAVE_WAIT);
      done = settle(reply, upto);
      // What did not fit may by now.
      if (done || unfit(reply)) again = 0;
      if (unfit(reply) && upto === edits) again = null;
    }
    sending = false;
    if (!done) unsent = !now.sending && !(now.sent && now.sent.revision > before);
    if (!over && !away && kept < edits && again !== null) timer = setTimeout(save, again);
    render();
  };

  // Tonarius answers when there is news, or after a while. One that stays away is
  // gone for good: what answers at its port then may be another program.
  const look = async () => {
    for (let missed = 0; !over;) {
      looking = new AbortController();
      // One that was away is to answer at once.
      const { status, value } = await post("/look", { seen: away ? 0 : now.seq }, LOOK_WAIT, looking.signal);
      if (status === 200 && fits(value)) {
        missed = 0;
        found();
        heard(value);
      } else if (status === 410) {
        end(value.over);
      } else if (status === 403 || ++missed > 5) {
        end("left");
      } else {
        lost();
        await pause(missed * 500);
      }
    }
  };

  const shut = (why) => {
    for (const it of document.querySelectorAll("header, .origin, .layout, footer")) it.hidden = true;
    $("shut").textContent = why;
  };

  const start = async () => {
    const ticket = document.body.dataset.ticket || location.hash.slice(1);
    document.body.removeAttribute("data-ticket");
    // Out of the address bar and the history.
    history.replaceState(null, "", "/");
    for (const it of document.querySelectorAll("header, .origin, .layout, footer")) it.hidden = true;
    const { status, value } = ticket ? await post("/claim", { ticket }, CLAIM_WAIT) : { status: 403 };
    if (status === 410) return shut(OVER[value.over].join(". "));
    if (status === 507) return shut("Tonarius could not read this page now. Open it again from Tonarius.");
    if (status !== 200 || !fits(value.now)) return shut("This page opens once. Open it again from Tonarius: your saved answers are there.");
    page = value;
    [secret, now] = [value.secret, value.now];
    delete page.secret;
    build();
    for (const it of document.querySelectorAll("header, .origin, .layout, footer")) it.hidden = false;
    $("save").addEventListener("click", () => {
      if (kept === edits) $("foot").textContent = $("foot").textContent.replace(/^[^·]*/, "Everything is saved ");
      else save();
    });
    $("send").addEventListener("click", send);
    $("next").addEventListener("click", () => {
      const at = items.findIndex((it) => it.card.contains(document.activeElement));
      const open = items.map((it, n) => [it, n]).filter(([it]) => !answered(it));
      const next = open.find(([, n]) => n > at) || open[0];
      if (next) goToItem(next[0]);
    });
    document.addEventListener("keydown", (key) => {
      // A reload would be a second claim of a page that opens once.
      if (key.key === "F5" || ((key.ctrlKey || key.metaKey) && key.key.toLowerCase() === "r")) key.preventDefault();
    });
    document.addEventListener("visibilitychange", () => { if (document.hidden && kept < edits) save(); });
    addEventListener("beforeunload", (leaving) => { if (kept < edits) leaving.preventDefault(); });
    render();
    if (now.over) end(now.over);
    look();
  };
  start();
})();
