"""Rökprov mot lokal server: inloggning med personas, behörighet och medlemslistan.

Kör: python scripts/smoke.py   (servern ska vara igång på http://127.0.0.1:8090 med seedad data)
"""
import base64
import http.cookiejar
import json
import socket
import sys
import urllib.error
import urllib.request

BASE = "http://127.0.0.1:8090"
ok = True


def client():
    return urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))


def call(op, method, path, body=None, headers=None):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(BASE + path, data=data, method=method)
    req.add_header("content-type", "application/json")
    for k, v in (headers or {}).items():
        req.add_header(k, v)
    try:
        with op.open(req) as r:
            raw = r.read()
            is_json = "json" in r.headers.get("content-type", "")
            return r.status, (json.loads(raw) if raw and is_json else raw), {k.lower(): v for k, v in r.headers.items()}
    except urllib.error.HTTPError as e:
        raw = e.read()
        return e.code, (json.loads(raw) if raw else None), {k.lower(): v for k, v in e.headers.items()}


def login(persona_prefix):
    op = client()
    _, personas, _ = call(op, "GET", "/auth/dev/personas")
    p = next(p for p in personas if p["persona"].startswith(persona_prefix))
    st, _, _ = call(op, "POST", "/auth/dev/login", {"account_id": p["account_id"]}, {"x-sn-csrf": "1"})
    assert st == 204, st
    return op


def check(cond, msg):
    global ok
    print(("OK   " if cond else "FAIL ") + msg)
    ok &= bool(cond)


anon = client()
check(call(anon, "GET", "/v1/me")[0] == 401, "anonym får 401 på /v1/me")
check(call(anon, "POST", "/auth/dev/login", {"account_id": "00000000-0000-0000-0000-000000000000"})[0] == 403,
      "POST utan CSRF-header nekas")


def raw_status(request: bytes) -> int:
    """Skickar bara headers och läser statusraden, utan att skicka någon kropp."""
    host, port = BASE.removeprefix("http://").split(":")
    with socket.create_connection((host, int(port)), timeout=5) as s:
        s.sendall(request)
        return int(s.recv(64).split(b" ")[1])


# Gränser (lärdom från PHP2Shell, docs/02-plan.md 7.7): inget tolkas före kontrollerna.
check(raw_status(b"POST /v1/me HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nx-sn-csrf: 1\r\n"
                 b"Content-Length: 1048577\r\n\r\n") == 413,
      "för stor kropp avvisas med 413 direkt på Content-Length, innan något läses")
bad = urllib.request.Request(BASE + "/v1/bodies/00000000-0000-0000-0000-000000000000/views", data=b"{ inte json",
                             method="POST", headers={"content-type": "application/json", "x-sn-csrf": "1"})
try:
    bad_status = anon.open(bad).status
except urllib.error.HTTPError as e:
    bad_status = e.code
check(bad_status == 401, "inloggning kontrolleras innan kroppen tolkas (trasig JSON från anonym ger 401, inte 400)")

reg = login("Medlemsregistrerare")
st, me, hdrs = call(reg, "GET", "/v1/me")
check(st == 200 and me["contexts"], f"registrerare /v1/me, kontexter: {[c['body_name'] for c in me['contexts']]}")
check(hdrs.get("x-content-type-options") == "nosniff" and hdrs.get("x-frame-options") == "DENY", "säkerhetsheaders finns")
group_id = next(c["body_id"] for c in me["contexts"] if c["body_kind"] == "group")
st, page, _ = call(reg, "GET", f"/v1/bodies/{group_id}/members?limit=500")
check(st == 200 and page["total"] > 50, f"registrerare ser kårens {page['total']} aktiva medlemmar ({page['took_ms']:.1f} ms)")
check(all(r["email"] is not None for r in page["items"] if r["is_leader"]), "registrerare ser ledares e-post")
check(any((r["national_id_masked"] or "").endswith("-****") for r in page["items"]), "personnummer maskat i listan")
troops = {r["troop"]["name"] for r in page["items"] if r["troop"]}
check(len(troops) >= 4, f"flera avdelningar: {sorted(troops)}")

st, body, _ = call(reg, "GET", f"/v1/bodies/{group_id}")
check(st == 200 and body["counts"]["waiting"] > 0,
      f"kår {body['name']}: {body['counts']}, brödsmulor {[a['name'] for a in body['ancestors']]}")
st, waiting, _ = call(reg, "GET", f"/v1/bodies/{group_id}/members?status=waiting&sort=waiting_since")
check(st == 200 and waiting["total"] == body["counts"]["waiting"], f"väntelista {waiting['total']} st sorterad på väntetid")
st, filt, _ = call(reg, "GET", f"/v1/bodies/{group_id}/members?troop_type=sparare,upptackare&leaders=false&sort=-birth_date")
check(st == 200 and all(r["troop"]["troop_type"] in ("sparare", "upptackare") for r in filt["items"]),
      f"filter spårare+upptäckare: {filt['total']} st")
dates = [r["birth_date"] for r in filt["items"]]
check(dates == sorted(dates, reverse=True), "sortering -birth_date fungerar")
st, missing, _ = call(reg, "GET", f"/v1/bodies/{group_id}/members?missing_guardian_email=true")
check(st == 200 and all(r["guardians_missing_email"] for r in missing["items"]),
      f"saknar e-post hos vårdnadshavare: {missing['total']} st")
check(call(reg, "GET", f"/v1/bodies/{group_id}/members?sort=evil;drop")[0] == 400, "okänd sorteringsnyckel ger 400")

person = page["items"][0]["id"]
st, detail, _ = call(reg, "GET", f"/v1/people/{person}")
check(st == 200 and "national_id_read" in detail["permissions"] and "attendance" not in detail,
      f"persondetalj: {len(detail['guardians'])} vårdnadshavare, flikar från moduler {[t['label'] for t in detail['module_tabs']]}")
st, pnr, _ = call(reg, "POST", f"/v1/people/{person}/reveal-national-id", None, {"x-sn-csrf": "1"})
check(st == 200 and pnr["national_id"][9:12] >= "980", "registrerare kan visa testpersonnummer (loggas)")

# Alla personfält (docs/04-faltkatalog.md)
leaders = [r for r in page["items"] if r["is_leader"]]
check(all(r["police_check"] in ("missing", "expired", "expiring", "valid") for r in leaders),
      f"registerutdrag krävs för ledare: {sorted({r['police_check'] for r in leaders})}")
check(any(r["fee_status"] for r in page["items"]) and any(r["mobile_phone"] for r in page["items"]),
      "listan har avgiftsstatus och mobilnummer")
st, pc, _ = call(reg, "GET", f"/v1/bodies/{group_id}/members?police_check=missing,expired&sort=police_check")
check(st == 200 and pc["total"] > 0 and all(r["police_check"] in ("missing", "expired") for r in pc["items"]),
      f"filter registerutdrag saknas/utgånget: {pc['total']} st")
st, fee, _ = call(reg, "GET", f"/v1/bodies/{group_id}/members?fee_status=unpaid,overdue&sort=fee")
check(st == 200 and all(r["fee_status"] in ("unpaid", "overdue") for r in fee["items"]),
      f"filter obetald avgift: {fee['total']} st")
check(call(reg, "GET", f"/v1/bodies/{group_id}/members?fee_status=gratis")[0] == 400, "ogiltigt avgiftsfilter ger 400")
groups = ("contact", "addresses", "preferences", "fees", "police_check", "follow_ups", "membership", "consents", "merits")
lid = leaders[0]["id"]
st, full, _ = call(reg, "GET", f"/v1/people/{lid}")
check(st == 200 and all(full.get(k) is not None for k in groups) and full["police_check"]["required"],
      f"registrerare ser alla fältgrupper för ledare ({len(full['fees'])} avgifter, {len(full['merits'])} meriter)")
fam = next((r for r in page["items"] if not r["is_leader"] and r["guardian_count"] > 0
            and (call(reg, "GET", f"/v1/people/{r['id']}")[1] or {}).get("household")), None)
if fam:
    _, famd, _ = call(reg, "GET", f"/v1/people/{fam['id']}")
    check(famd["household"]["members"] and famd["guardians"][0]["position"] == 1,
          f"hushåll {famd['household']['name']}: {len(famd['household']['members'])} till")
else:
    check(False, "hittade inget hushåll i kåren")

# Läsbara nycklar (group-1001) och organisationsöversikten
grp = next(c for c in me["contexts"] if c["body_kind"] == "group")
key = f"group-{grp['body_number']}"
st, by_key, _ = call(reg, "GET", f"/v1/bodies/{key}")
check(st == 200 and by_key["id"] == group_id and by_key["number"] == grp["body_number"], f"uppslag med nyckel {key}")
check([call(reg, "GET", f"/v1/bodies/{bad}")[0] for bad in ("group-01001", "kar-1001", "group-x")] == [404] * 3,
      "ogiltiga nycklar ger 404")
check(all(a["number"] > 0 for a in by_key["ancestors"]) and not any(a["accessible"] for a in by_key["ancestors"]),
      "brödsmulor har nummer, och registraren får inte öppna distrikt/förbund")
st, tree, _ = call(reg, "GET", f"/v1/bodies/{key}/descendants?depth=2")
troops_in_tree = [n for n in tree["items"] if n["kind"] == "troop"]
check(st == 200 and troops_in_tree and all(n["depth"] in (1, 2) for n in tree["items"])
      and sum(n["counts"]["scouts"] + n["counts"]["leaders"] for n in troops_in_tree) == body["counts"]["active"],
      f"organisationsträd: {len(tree['items'])} enheter, antal stämmer med kåren ({tree['took_ms']:.1f} ms)")
st, lst, _ = call(reg, "GET", f"/v1/bodies/{key}/descendants?kind=troop&sort=-scouts")
scouts = [n["counts"]["scouts"] for n in lst["items"]]
check(st == 200 and scouts == sorted(scouts, reverse=True) and all(n["path"] == [] for n in lst["items"]),
      "listvy: avdelningar sorterade på antal scouter")
st, kids, _ = call(reg, "GET", f"/v1/bodies/{key}/children")
check(st == 200 and sum(c["active"] for c in kids) == body["counts"]["active"]
      and sum(c["leaders"] for c in kids) == body["counts"]["leaders"],
      f"underenheter: {len(kids)} st, summan stämmer med kåren")
check(call(reg, "GET", f"/v1/bodies/{key}/descendants?sort=evil")[0] == 400, "okänd sortering i trädet ger 400")

# Sparade vyer (på servern, delbara i enheten)
kar = login("Kårordförande")
st, mine, _ = call(reg, "POST", f"/v1/bodies/{key}/views",
                   {"list": "members", "name": "Mina spårare", "query": "offset=100&troop_type=sparare&sort=name"},
                   {"x-sn-csrf": "1"})
check(st == 201 and mine["query"] == "sort=name&troop_type=sparare" and mine["mine"] and not mine["shared"],
      "spara egen vy (frågan normaliseras, paginering tas bort)")
st, shared, _ = call(reg, "POST", f"/v1/bodies/{key}/views",
                     {"list": "members", "name": "Ledare utan registerutdrag", "query": "leaders=true&police_check=missing,expired",
                      "shared": True}, {"x-sn-csrf": "1"})
st, kviews, _ = call(kar, "GET", f"/v1/bodies/{key}/views?list=members")
check(st == 200 and [v["name"] for v in kviews] == ["Ledare utan registerutdrag"] and not kviews[0]["mine"],
      "kårordförande ser den delade vyn men inte registrarens egna")
check(call(kar, "DELETE", f"/v1/views/{mine['id']}", None, {"x-sn-csrf": "1"})[0] == 404,
      "andras egna vyer går inte att ta bort (404)")
check(call(leader_probe := login("Avdelningsledare"), "GET", f"/v1/bodies/{key}/views?list=members")[0] == 404,
      "vyer i en enhet man inte ser är dolda")
check(all(call(reg, "DELETE", f"/v1/views/{v['id']}", None, {"x-sn-csrf": "1"})[0] == 204 for v in (mine, shared))
      and call(reg, "GET", f"/v1/bodies/{key}/views?list=members")[1] == [], "ta bort egna vyer")

leader = login("Avdelningsledare")
st, lme, _ = call(leader, "GET", "/v1/me")
troop_ctx = next(c for c in lme["contexts"] if c["body_kind"] == "troop")
check(call(leader, "GET", f"/v1/bodies/{group_id}/members")[0] == 404, "avdelningsledare kan inte lista hela kåren (404)")
st, tpage, _ = call(leader, "GET", f"/v1/bodies/{troop_ctx['body_id']}/members")
check(st == 200 and all(r["troop"]["id"] == troop_ctx["body_id"] for r in tpage["items"]),
      f"avdelningsledare ser {tpage['total']} i {troop_ctx['body_name']}")
other = next(r["id"] for r in page["items"] if r["troop"] and r["troop"]["id"] != troop_ctx["body_id"])
check(call(leader, "GET", f"/v1/people/{other}")[0] == 404, "avdelningsledare kan inte se scout i annan avdelning")
check(call(leader, "POST", f"/v1/people/{tpage['items'][0]['id']}/reveal-national-id", None, {"x-sn-csrf": "1"})[0] == 403,
      "avdelningsledare får inte visa personnummer")
check(all(r["fee_status"] is None for r in tpage["items"]) and "fee_status" in tpage["redacted_fields"],
      "avdelningsledare ser inte avgifter (maskas)")
check(call(leader, "GET", f"/v1/bodies/{key}/descendants")[0] == 404, "avdelningsledare ser inte kårens organisationsträd")
st, tb, _ = call(leader, "GET", f"/v1/bodies/troop-{troop_ctx['body_number']}")
check(st == 200 and [a["accessible"] for a in tb["ancestors"]] == [False] * len(tb["ancestors"]),
      f"avdelning via nyckel troop-{troop_ctx['body_number']}, överliggande enheter ej klickbara")
st, leak, _ = call(leader, "GET", f"/v1/bodies/{troop_ctx['body_id']}/members?fee_status=paid,unpaid,overdue")
check(st == 200 and leak["total"] == 0, "avgiftsfilter läcker inget utan ekonomibehörighet")
st, ld, _ = call(leader, "GET", f"/v1/people/{tpage['items'][0]['id']}")
check(st == 200 and ld["fees"] is None and ld["note"] is None and ld["police_check"] is not None,
      "avdelningsledare: registerutdrag ja, avgifter och anteckning nej")

# Närvaro (vecka 3)
tkey = f"troop-{troop_ctx['body_number']}"
st, mx, _ = call(leader, "GET", f"/v1/bodies/{tkey}/attendance")
past = [m for m in mx["meetings"] if m["is_past"]]
check(st == 200 and mx["can_write"] and past and len(mx["people"]) >= tpage["total"]
      and all(len(p["statuses"]) == len(mx["meetings"]) for p in mx["people"]),
      f"närvarolista {mx['term']}: {len(mx['meetings'])} möten × {len(mx['people'])} personer")
st, created, _ = call(leader, "POST", f"/v1/bodies/{tkey}/meetings",
                      {"name": "Rökprov", "date": "2027-02-02", "time": "18:00", "duration_min": 90,
                       "repeat_until": "2027-02-23", "skip_dates": ["2027-02-16"]}, {"x-sn-csrf": "1"})
check(st == 201 and [m["date"] for m in created] == ["2027-02-02", "2027-02-09", "2027-02-23"]
      and all(m["time"] == "18:00" and m["starts_at"].startswith(m["date"] + "T17:00") for m in created),
      "planera veckoserie med överhoppat lov, svensk tid → UTC")
mid = created[0]["id"]
st, md, _ = call(leader, "GET", f"/v1/meetings/{mid}")
entries = [{"person_id": r["id"], "status": "present"} for r in md["roster"]]
entries[0]["status"] = "excused"
st, saved, _ = call(leader, "PUT", f"/v1/meetings/{mid}/attendance", {"entries": entries}, {"x-sn-csrf": "1"})
check(st == 200 and saved["meeting"]["present"] == len(entries) - 1 and saved["meeting"]["excused"] == 1,
      f"registrera närvaro: {saved['meeting']['present']} närvarande, 1 förhinder")
st, again, _ = call(leader, "PUT", f"/v1/meetings/{mid}/attendance", {"entries": entries[:2]}, {"x-sn-csrf": "1"})
check(st == 200 and again["meeting"]["present"] + again["meeting"]["excused"] == 2, "helhetsuppdatering ersätter närvaron")
check(call(leader, "PUT", f"/v1/meetings/{mid}/attendance",
           {"entries": [{"person_id": "00000000-0000-0000-0000-000000000000", "status": "present"}]}, {"x-sn-csrf": "1"})[0] == 400,
      "person utanför avdelningen ger 400")
check(all(call(leader, "DELETE", f"/v1/meetings/{m['id']}", None, {"x-sn-csrf": "1"})[0] == 204 for m in created)
      and call(leader, "GET", f"/v1/meetings/{mid}")[0] == 404, "ta bort planerade möten")
st, summ, _ = call(reg, "GET", f"/v1/bodies/{key}/attendance/summary")
check(st == 200 and len(summ["troops"]) >= 4 and any(t["held"] > 0 for t in summ["troops"]),
      f"närvaroöversikt för kåren: {len(summ['troops'])} avdelningar")
check(call(reg, "PUT", f"/v1/meetings/{past[-1]['id']}/attendance", {"entries": []}, {"x-sn-csrf": "1"})[0] == 403,
      "medlemsregistrerare kan läsa men inte registrera närvaro (403)")
other_troop = next(t for t in summ["troops"] if t["troop"]["number"] != troop_ctx["body_number"])
check(call(leader, "GET", f"/v1/bodies/troop-{other_troop['troop']['number']}/attendance")[0] == 404
      and call(leader, "GET", f"/v1/meetings/{other_troop['last_meeting_id']}")[0] == 404,
      "avdelningsledare ser inte andra avdelningars närvaro")

# Bidrag och DAK (vecka 4)
st, gr, _ = call(reg, "GET", f"/v1/bodies/{key}/grants")
check(st == 200 and gr["rules"] and gr["rules"]["municipality_code"] == "1480" and not gr["problems"]
      and gr["held"] == len(gr["meetings"]) and 0 < gr["approved"] <= gr["held"]
      and gr["amount_ore"] == sum(t["amount_ore"] for t in gr["troops"]) == sum(m["amount_ore"] for m in gr["meetings"]),
      f"bidragsunderlag Göteborg: {gr['approved']}/{gr['held']} godkända, {gr['amount_ore'] / 100:.2f} kr")
check(all(m["issues"] for m in gr["meetings"] if not m["approved"]), "underkända sammankomster har förklaring")
st, xml, hdrs = call(reg, "GET", f"/v1/bodies/{tkey}/grants/dak")
text = xml.decode() if isinstance(xml, bytes) else ""
import re
pnrs = re.findall(r"<Personnummer>(\d*)</Personnummer>", text)
check(st == 200 and "attachment" in hdrs.get("content-disposition", "") and 'kommunID="1480"' in text
      and 'version="2.2"' in text and pnrs and all(len(p) == 12 and p[8:10] in ("98", "99") for p in pnrs),
      f"DAK 2.2-fil med {len(pnrs)} personer (testpersonnummer, 12 siffror)")
st, lgr, _ = call(leader, "GET", f"/v1/bodies/{tkey}/grants")
check(st == 200 and not lgr["can_export_dak"] and call(leader, "GET", f"/v1/bodies/{tkey}/grants/dak")[0] == 403,
      "avdelningsledare ser underlaget men får inte ladda ner personnummer (403)")
check(call(login("Distriktsordförande"), "GET", "/v1/bodies/district-1/grants")[0] == 400, "bidrag tas fram per kår eller avdelning")

# Kalenderprenumeration (iCal)
st, sub, _ = call(leader, "POST", f"/v1/bodies/{tkey}/calendar", None, {"x-sn-csrf": "1"})
feed_path = sub["url"].removeprefix(BASE) if st == 201 else ""
st, ics, hdrs = call(anon, "GET", feed_path)
ics_text = ics.decode() if isinstance(ics, bytes) else ""
check(st == 200 and hdrs.get("content-type", "").startswith("text/calendar") and ics_text.count("BEGIN:VEVENT") >= 5
      and "@example.org" not in ics_text and "070-" not in ics_text,
      f"iCal-flöde utan inloggning: {ics_text.count('BEGIN:VEVENT')} möten, inga personuppgifter")
st, sub2, _ = call(leader, "POST", f"/v1/bodies/{tkey}/calendar", None, {"x-sn-csrf": "1"})
check(call(anon, "GET", feed_path)[0] == 404 and call(anon, "GET", sub2["url"].removeprefix(BASE))[0] == 200,
      "ny kalenderadress ersätter den gamla")
check(call(leader, "DELETE", f"/v1/bodies/{tkey}/calendar", None, {"x-sn-csrf": "1"})[0] == 204
      and call(anon, "GET", sub2["url"].removeprefix(BASE))[0] == 404 and call(anon, "GET", "/ical/abc.ics")[0] == 404,
      "återkallad eller ogiltig kalenderadress ger 404")

# Massåtgärder (vecka 5). Torrkörning ändrar inget; flytten görs och återställs.
csrf = {"x-sn-csrf": "1"}
st, tl, _ = call(reg, "GET", f"/v1/bodies/{key}/descendants?kind=troop")
troop_ids = [n["id"] for n in tl["items"] if n.get("troop_type") not in (None, "annan")]
st, wl, _ = call(reg, "GET", f"/v1/bodies/{group_id}/members?status=waiting&sort=waiting_since&limit=2")
wait_ids = [r["id"] for r in wl["items"]]
st, dry, _ = call(reg, "POST", f"/v1/bodies/{key}/bulk",
                  {"action": "admit", "person_ids": wait_ids, "troop_id": troop_ids[0], "dry_run": True}, csrf)
_, body_after, _ = call(reg, "GET", f"/v1/bodies/{group_id}")
check(st == 200 and dry["dry_run"] and dry["changed"] == len(wait_ids) and all(r["from"] == "Väntelista" for r in dry["rows"])
      and body_after["counts"]["waiting"] == body["counts"]["waiting"],
      f"torrkörning: {dry['changed']} skulle tas in från väntelistan, inget ändras")
mover = next(r for r in page["items"] if not r["is_leader"] and r["troop"] and r["troop"]["id"] != troop_ids[-1])
orig_troop = mover["troop"]["id"]
orig_patrol = (mover.get("patrol") or {}).get("id")
st, mv, _ = call(reg, "POST", f"/v1/bodies/{key}/bulk",
                 {"action": "move", "person_ids": [mover["id"]], "troop_id": troop_ids[-1]}, csrf)
_, moved, _ = call(reg, "GET", f"/v1/people/{mover['id']}")
check(st == 200 and mv["changed"] == 1 and (moved.get("troop") or {}).get("id") == troop_ids[-1],
      f"flytta {mv['rows'][0]['name']}: {mv['rows'][0]['from']} → {mv['rows'][0]['to']}")
st, back, _ = call(reg, "POST", f"/v1/bodies/{key}/bulk",
                   {"action": "move", "person_ids": [mover["id"]], "troop_id": orig_troop, "patrol_id": orig_patrol}, csrf)
check(st == 200 and back["changed"] == 1, "flytten återställd")
st, skip, _ = call(reg, "POST", f"/v1/bodies/{key}/bulk",
                   {"action": "admit", "person_ids": [mover["id"]], "troop_id": troop_ids[0], "dry_run": True}, csrf)
check(st == 200 and skip["changed"] == 0 and skip["rows"][0]["outcome"] == "skip", "aktiv medlem kan inte tas in igen (skip)")
check(call(leader, "POST", f"/v1/bodies/{key}/bulk",
           {"action": "move", "person_ids": [mover["id"]], "troop_id": orig_troop, "dry_run": True}, csrf)[0] == 404,
      "avdelningsledare kan inte göra massåtgärder i kåren (404)")

# Vem har sett mina uppgifter (revisionslogg per person)
st, alog, _ = call(kar, "GET", f"/v1/people/{person}/audit")
check(st == 200 and any(e["action"] == "person.national_id.reveal" for e in alog["entries"]) and alog["views_by_others"] > 0,
      f"kårordförande ser loggen för en medlem: {len(alog['entries'])} händelser")
_, mlog, _ = call(kar, "GET", f"/v1/people/{mover['id']}/audit")
check(sum(e["action"] == "bulk.move" for e in mlog["entries"]) >= 2, "flyttarna syns i personens logg")
check(call(reg, "GET", f"/v1/people/{person}/audit")[0] == 404, "registrerare saknar loggbehörighet (404)")

# Scoutnet-kompatibelt API med API-nycklar (planen 6.4)
def basic(user, pw):
    return {"authorization": "Basic " + base64.b64encode(f"{user}:{pw}".encode()).decode()}


gno = grp["body_number"]
st, k1, _ = call(reg, "POST", f"/v1/bodies/{key}/api-keys",
                 {"name": "Skojjt", "scopes": ["memberlist:contact", "memberlist:ssno"]}, csrf)
check(st == 201 and k1["key"].startswith("sn2_") and k1["username"] == str(gno)
      and k1["info"]["scopes"] == ["memberlist", "memberlist:contact", "memberlist:ssno"],
      "skapa API-nyckel (visas en gång, memberlist läggs till)")
st, ml, _ = call(anon, "GET", "/api/group/memberlist", None, basic(gno, k1["key"]))
rows_ml = list((ml or {}).get("data", {}).values())
check(st == 200 and len(rows_ml) == body["counts"]["active"] and "labels" in ml
      and all(set(r["member_no"]) == {"value", "raw_value"} for r in rows_ml)
      and any("ssno" in r for r in rows_ml) and any("email" in r for r in rows_ml),
      f"Scoutnet-format via Basic: {len(rows_ml)} medlemmar med {{value, raw_value}}")
st, mlw, _ = call(anon, "GET", "/api/group/memberlist?waiting=1", None, basic(gno, k1["key"]))
check(st == 200 and len(mlw["data"]) == body["counts"]["waiting"], f"väntelistan: {len(mlw['data'])} st")
st, _, hdrs = call(anon, "GET", f"/api/group/memberlist?id={gno}&key={k1['key']}")
check(st == 200 and hdrs.get("deprecation"), "nyckel i frågan fungerar men markeras som avrådd (Deprecation)")
st, _, hdrs = call(anon, "GET", "/api/group/memberlist", None, basic(gno, "sn2_fel"))
check(st == 401 and hdrs.get("www-authenticate", "").startswith("Basic"), "fel nyckel ger 401")
check(call(anon, "GET", "/api/group/memberlist", None, basic(gno + 1, k1["key"]))[0] == 401, "nyckeln gäller bara sin kår")
check(call(kar, "POST", f"/v1/bodies/{key}/api-keys", {"name": "X", "scopes": ["memberlist:ssno"]}, csrf)[0] == 403,
      "kårordförande kan inte ge en integration personnummer (403)")
st, k2, _ = call(kar, "POST", f"/v1/bodies/{key}/api-keys", {"name": "Bara namn", "scopes": []}, csrf)
_, ml2, _ = call(anon, "GET", "/api/group/memberlist", None, basic(gno, k2["key"]))
check(st == 201 and not any("ssno" in r or "email" in r for r in ml2["data"].values()),
      "nyckel utan extra behörigheter: inga personnummer eller kontaktuppgifter")
st, keys, _ = call(reg, "GET", f"/v1/bodies/{key}/api-keys")
check(st == 200 and {k1["info"]["id"], k2["info"]["id"]} <= {k["id"] for k in keys}
      and all(k["last_used_at"] for k in keys if k["id"] == k1["info"]["id"]),
      "nyckellistan visar senaste användning")
check(call(leader, "GET", f"/v1/bodies/{key}/api-keys")[0] == 404, "avdelningsledare ser inte kårens nycklar")
check(all(call(reg, "DELETE", f"/v1/api-keys/{k['info']['id']}", None, csrf)[0] == 204 for k in (k1, k2))
      and call(anon, "GET", "/api/group/memberlist", None, basic(gno, k1["key"]))[0] == 401,
      "återkallad nyckel slutar fungera direkt")
_, plog, _ = call(kar, "GET", f"/v1/people/{person}/audit")
check(any(e["action"] == "compat.memberlist" and "«Skojjt»" in e["description"] and "personnummer" in e["description"]
          for e in plog["entries"]), "integrationens hämtningar syns i personens logg med namn")

# Moduler: val per enhet med arv nedåt, låsning och beroenden (docs/06-moduler.md)
dist = login("Distriktsordförande")
st, cat, _ = call(kar, "GET", "/v1/modules")
mods_by_id = {m["id"]: m for m in cat or []}
check(st == 200 and {"attendance", "grants", "statistics", "integrations"}
      <= {i for i, m in mods_by_id.items() if m["availability"] == "available"}
      and mods_by_id["grants"]["depends_on"] == ["attendance"] and all(m["availability"] == "available" for m in cat),
      f"modulkatalog: {len(cat)} moduler, Bidrag kräver Närvaro, alla planerade moduler finns nu")
st, kb, _ = call(kar, "GET", f"/v1/bodies/{key}")
check(st == 200 and [n["segment"] for n in kb["nav"]] == ["narvaro", "bidrag", "statistik", "epost", "fakturering", "statsbidrag", "arrangemang", "integrationer"],
      "kårens menyval kommer från modulerna")
_, lb, _ = call(leader, "GET", f"/v1/bodies/{tkey}")
check([n["segment"] for n in lb["nav"]] == ["narvaro", "bidrag", "marken", "statistik", "epost", "statsbidrag", "arrangemang"],
      "avdelningsledaren ser bara modulerna hen har behörighet till")
check(call(reg, "PUT", f"/v1/bodies/{key}/modules/grants", {"enabled": False}, csrf)[0] == 403,
      "registrerare får inte välja moduler (403)")
st, conflict, _ = call(kar, "PUT", f"/v1/bodies/{key}/modules/attendance", {"enabled": False}, csrf)
check(st == 409 and "Bidrag" in (conflict or {}).get("detail", ""), "Närvaro kan inte stängas av medan Bidrag är på (409)")
st, mods, _ = call(kar, "PUT", f"/v1/bodies/{key}/modules/grants", {"enabled": False}, csrf)
grants_mod = next(m for m in mods if m["id"] == "grants")
st2, off, _ = call(reg, "GET", f"/v1/bodies/{tkey}/grants")
check(st == 200 and not grants_mod["enabled"] and grants_mod["source"] == "own" and st2 == 404
      and off["code"] == "module_disabled", "kåren stänger av Bidrag: även avdelningen får 404 module_disabled")
_, kb2, _ = call(kar, "GET", f"/v1/bodies/{key}")
check("grants" not in kb2["modules"] and "bidrag" not in [n["segment"] for n in kb2["nav"]], "Bidrag försvinner ur menyn")
check(call(anon, "GET", f"/v1/bodies/{key}/grants")[0] == 401, "en avstängd modul avslöjar inget för anonyma (401)")
st, _, _ = call(kar, "PUT", f"/v1/bodies/{key}/modules/attendance", {"enabled": False}, csrf)
st3, mt, _ = call(leader, "GET", f"/v1/meetings/{past[0]['id']}")
check(st == 200 and st3 == 404 and mt["code"] == "module_disabled", "när Närvaro är av nås möten inte heller via sitt id")
check(call(kar, "PUT", f"/v1/bodies/{key}/modules/attendance", {"enabled": None}, csrf)[0] == 200
      and call(kar, "PUT", f"/v1/bodies/{key}/modules/grants", {"enabled": None}, csrf)[0] == 200
      and call(reg, "GET", f"/v1/bodies/{tkey}/grants")[0] == 200, "tillbaka till ärvt val: Bidrag fungerar igen")
dkey = "district-" + str(next(a["number"] for a in kb["ancestors"] if a["kind"] == "district"))
st, _, _ = call(dist, "PUT", f"/v1/bodies/{dkey}/modules/statistics", {"enabled": False, "locked": True}, csrf)
_, km, _ = call(kar, "GET", f"/v1/bodies/{key}/modules")
stat_mod = next(m for m in km if m["id"] == "statistics")
check(st == 200 and not stat_mod["enabled"] and stat_mod["locked_by"] and not stat_mod["can_change"]
      and call(kar, "GET", f"/v1/bodies/{key}/statistics")[0] == 404,
      f"distriktet stänger av och låser Statistik: kåren ser \"låst av {stat_mod['locked_by']}\"")
check(call(kar, "PUT", f"/v1/bodies/{key}/modules/statistics", {"enabled": True}, csrf)[0] == 409,
      "kåren kan inte ändra ett låst val (409)")
check(call(dist, "PUT", f"/v1/bodies/{dkey}/modules/statistics", {"enabled": None}, csrf)[0] == 200
      and call(kar, "GET", f"/v1/bodies/{key}/statistics")[0] == 200, "distriktet tar bort låset")
check(call(kar, "PUT", f"/v1/bodies/{key}/modules/finns_inte", {"enabled": True}, csrf)[0] == 404,
      "en okänd modul kan inte slås på (404)")
check(call(leader, "PUT", f"/v1/bodies/{tkey}/modules/statistics", {"enabled": False}, csrf)[0] == 403,
      "avdelningsledare kan inte välja moduler")

# Modul Statistik: bara antal, inga personuppgifter
st, stat, _ = call(kar, "GET", f"/v1/bodies/{key}/statistics")
ages = sum(a["female"] + a["male"] + a["other"] for a in stat["age_groups"])
check(st == 200 and stat["totals"]["active"] == kb["counts"]["active"] == ages
      and stat["trend"][-1]["active"] == stat["totals"]["active"] and len(stat["flows"]) == 6
      and stat["attendance_included"] and all(0 <= (t["attendance_pct"] or 0) <= 1 for t in stat["troop_types"]),
      f"statistik för kåren: {stat['totals']['active']} aktiva, trend {[t['active'] for t in stat['trend']]} "
      f"({stat['took_ms']:.0f} ms)")
st, dstat, _ = call(dist, "GET", f"/v1/bodies/{dkey}/statistics")
check(st == 200 and dstat["totals"]["active"] > stat["totals"]["active"] and dstat["waiting"],
      f"statistik för distriktet: {dstat['totals']['active']} aktiva ({dstat['took_ms']:.0f} ms)")
st, tstat, _ = call(leader, "GET", f"/v1/bodies/{tkey}/statistics")
check(st == 200 and tstat["flows"] == [] and tstat["trend"][-1]["active"] > 0,
      "statistik för avdelningen räknas på placeringar")

# Utbyggnadspunkter i kärnan (docs/06-moduler.md, avsnitt 4.2): behörigheter och flikar från
# moduler, händelser via outboxen, jobbkön och webhooks som första mottagare.
st, perms, _ = call(reg, "GET", "/v1/permissions")
pby = {p["key"]: p for p in perms}
check(st == 200 and pby["attendance_read"]["module"] == "attendance" and pby["members_read"]["module"] is None
      and {"ledare", "avdelningsledare"} <= {r["key"] for r in pby["attendance_write"]["roles"]}
      and "kassor" not in {r["key"] for r in pby["attendance_read"]["roles"]},
      f"behörighetskatalog: {len(perms)} behörigheter, varav {sum(1 for p in perms if p['module'])} från moduler")
check(any(t["module"] == "attendance" and t["key"] == "narvaro" for t in detail["module_tabs"]),
      "personkortet får fliken Närvaro från modulen")
st, patt, _ = call(reg, "GET", f"/v1/people/{person}/attendance")
check(st == 200 and patt["recorded"] >= patt["present"] and all(m["troop"]["kind"] == "troop" for m in patt["meetings"]),
      f"modulens anrop för fliken: {patt['present']} av {patt['recorded']} möten {patt['term']}")
selfp = login("Scout")
_, sme2, _ = call(selfp, "GET", "/v1/me")
st, own_att, _ = call(selfp, "GET", f"/v1/people/{sme2['person_id']}/attendance")
_, own_card, _ = call(selfp, "GET", f"/v1/people/{sme2['person_id']}")
check(st == 200 and any(t["key"] == "narvaro" for t in own_card["module_tabs"])
      and call(selfp, "GET", f"/v1/people/{person}/attendance")[0] == 404,
      "scouten ser sin egen närvaro, men inte andras")
call(kar, "PUT", f"/v1/bodies/{key}/modules/grants", {"enabled": False}, csrf)
call(kar, "PUT", f"/v1/bodies/{key}/modules/attendance", {"enabled": False}, csrf)
_, off_card, _ = call(reg, "GET", f"/v1/people/{person}")
st, off_att, _ = call(reg, "GET", f"/v1/people/{person}/attendance")
check(not any(t["module"] == "attendance" for t in off_card["module_tabs"]) and st == 404
      and off_att["code"] == "module_disabled", "Närvaro av: fliken försvinner och anropet spärras av kärnan")
call(kar, "PUT", f"/v1/bodies/{key}/modules/attendance", {"enabled": None}, csrf)
call(kar, "PUT", f"/v1/bodies/{key}/modules/grants", {"enabled": None}, csrf)

# Webhooks: en mottagare på den egna datorn tar emot händelser, och signaturen kontrolleras.
import base64 as _b64, hashlib, hmac, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

received = []


class Hook(BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers["content-length"]))
        received.append(({k.lower(): v for k, v in self.headers.items()}, body))
        self.send_response(204)
        self.end_headers()

    def log_message(self, *args):
        pass


hook_srv = ThreadingHTTPServer(("127.0.0.1", 0), Hook)
threading.Thread(target=hook_srv.serve_forever, daemon=True).start()
hook_url = f"http://127.0.0.1:{hook_srv.server_port}/scoutnet"


def wait_for(pred, seconds=10):
    end = time.time() + seconds
    while time.time() < end:
        hit = next((r for r in received if pred(json.loads(r[1]))), None)
        if hit:
            return hit
        time.sleep(0.1)
    return None


def verify(secret, headers, body):
    key = _b64.b64decode(secret.removeprefix("whsec_"))
    signed = f"{headers['webhook-id']}.{headers['webhook-timestamp']}.".encode() + body
    expected = "v1," + _b64.b64encode(hmac.new(key, signed, hashlib.sha256).digest()).decode()
    return hmac.compare_digest(expected, headers["webhook-signature"])


check(call(reg, "POST", f"/v1/bodies/{key}/webhooks", {"url": "https://10.0.0.5/x"}, csrf)[0] == 400
      and call(reg, "POST", f"/v1/bodies/{key}/webhooks", {"url": "https://169.254.169.254/latest"}, csrf)[0] == 400,
      "webhooks till interna nät avvisas (SSRF)")
check(call(leader, "GET", f"/v1/bodies/{key}/webhooks")[0] == 404, "avdelningsledare ser inte kårens webhooks")
st, wh, _ = call(reg, "POST", f"/v1/bodies/{key}/webhooks",
                 {"url": hook_url, "description": "Kårens system", "events": ["placement.changed"]}, csrf)
check(st == 201 and wh["secret"].startswith("whsec_") and wh["info"]["events"] == ["placement.changed"],
      "webhook skapad, nyckeln visas en gång")
t0 = time.time()
st, _, _ = call(reg, "POST", f"/v1/webhooks/{wh['info']['id']}/ping", None, csrf)
ping = wait_for(lambda e: e["type"] == "integrations.ping")
check(st == 202 and ping is not None and verify(wh["secret"], *ping),
      f"testhändelse levererad och signerad ({(time.time() - t0) * 1000:.0f} ms genom outbox, kö och anrop)")
st, mv2, _ = call(reg, "POST", f"/v1/bodies/{key}/bulk",
                  {"action": "move", "person_ids": [mover["id"]], "troop_id": troop_ids[-1]}, csrf)
moved_ev = wait_for(lambda e: e["type"] == "placement.changed" and e["subject"]["id"] == mover["id"])
payload = json.loads(moved_ev[1]) if moved_ev else {}
check(moved_ev is not None and verify(wh["secret"], *moved_ev) and payload["data"]["troop_id"] == troop_ids[-1]
      and payload["body"]["kind"] == "group" and "first_name" not in json.dumps(payload),
      "flytten ger placement.changed till kårens system, med id:n men utan personuppgifter")
call(reg, "POST", f"/v1/bodies/{key}/bulk",
     {"action": "move", "person_ids": [mover["id"]], "troop_id": orig_troop, "patrol_id": orig_patrol}, csrf)
time.sleep(0.5)
check(not any(json.loads(b)["type"] == "attendance.recorded" for _, b in received),
      "mottagaren får bara de händelser den har valt")
st, whl, _ = call(reg, "GET", f"/v1/bodies/{key}/webhooks")
delivered = [d for d in whl["deliveries"] if d["status"] == "delivered"]
check(st == 200 and len(whl["endpoints"]) == 1 and len(delivered) >= 3 and all(d["response_status"] == 204 for d in delivered),
      f"leveranslogg: {len(delivered)} levererade")
check(call(reg, "DELETE", f"/v1/webhooks/{wh['info']['id']}", None, csrf)[0] == 204
      and call(reg, "GET", f"/v1/bodies/{key}/webhooks")[2] is not None
      and not call(reg, "GET", f"/v1/bodies/{key}/webhooks")[1]["endpoints"], "webhook borttagen")
hook_srv.shutdown()

# Modul Märken och programmet (docs/moduler/marken.md)
st, prog, _ = call(leader, "GET", f"/v1/bodies/{tkey}/program")
pmap = prog["map"]
steps_by_id = {x["id"]: x for x in pmap["steps"]} if pmap else {}
check(st == 200 and pmap and len(pmap["steps"]) >= 8 and pmap["paths"] and prog["can_write"] and prog["scouts"]
      and any(m["step_ids"] for m in prog["meetings"]),
      f"Märken: kartan {pmap and pmap['name']}, {len(prog['scouts'])} scouter, {len(prog['pending'])} väntar på godkännande")
check(any(t["module"] == "program" for t in call(leader, "GET", f"/v1/people/{prog['scouts'][0]['id']}")[1]["module_tabs"]),
      "personkortet får fliken Märken")
# Koppla ett steg till ett möte, och låt närvaron pricka av det via händelsen attendance.recorded.
att_step = next(x for x in pmap["steps"] if x["completion"] == "attendance")
target = next(m for m in prog["meetings"] if m["meeting"]["is_past"] and m["meeting"]["present"] > 0)
mid2 = target["meeting"]["id"]
_, md2, _ = call(leader, "GET", f"/v1/meetings/{mid2}")
original = [{"person_id": r["id"], "status": r["status"]} for r in md2["roster"] if r["status"]]
scouts_at = [r["id"] for r in md2["roster"] if not r["is_leader"]]
st, tagged, _ = call(leader, "PUT", f"/v1/meetings/{mid2}/program-steps", {"step_ids": target["step_ids"] + [att_step["id"]]}, csrf)
check(st == 200 and att_step["id"] in tagged["step_ids"], f"mötet {target['meeting']['name']} genomför steget {att_step['name']}")
call(leader, "PUT", f"/v1/meetings/{mid2}/attendance",
     {"entries": [{"person_id": r["id"], "status": "present"} for r in md2["roster"]]}, csrf)
t0 = time.time()
while time.time() - t0 < 10:
    _, prog2, _ = call(leader, "GET", f"/v1/bodies/{tkey}/program")
    have = {sc["id"] for sc in prog2["scouts"] if att_step["id"] in sc["done"]}
    if all(p in have for p in scouts_at if p in {sc["id"] for sc in prog2["scouts"]}):
        break
    time.sleep(0.2)
check(all(p in have for p in scouts_at if p in {sc["id"] for sc in prog2["scouts"]}),
      f"närvaron prickar av steget för alla närvarande ({(time.time() - t0) * 1000:.0f} ms via händelsen)")
call(leader, "PUT", f"/v1/meetings/{mid2}/program-steps", {"step_ids": target["step_ids"]}, csrf)
call(leader, "PUT", f"/v1/meetings/{mid2}/attendance", {"entries": original}, csrf)
if prog2["pending"]:
    pend = prog2["pending"][0]
    st, prog3, _ = call(leader, "POST", f"/v1/bodies/{tkey}/program/progress",
                        {"person_ids": [pend["person_id"]], "step_id": pend["step_id"], "action": "approve"}, csrf)
    sc3 = next(sc for sc in prog3["scouts"] if sc["id"] == pend["person_id"])
    check(st == 200 and pend["step_id"] in sc3["done"], f"ledaren godkänner {steps_by_id[pend['step_id']]['name']} för {pend['name']}")
lead_step = next(x for x in pmap["steps"] if x["completion"] == "leader")
who = next(sc for sc in prog2["scouts"] if lead_step["id"] not in sc["done"] and lead_step["id"] not in sc["pending"])
st, pc, _ = call(leader, "POST", f"/v1/bodies/{tkey}/program/progress",
                 {"person_ids": [who["id"]], "step_id": lead_step["id"], "action": "complete"}, csrf)
st2, pu, _ = call(leader, "POST", f"/v1/bodies/{tkey}/program/progress",
                  {"person_ids": [who["id"]], "step_id": lead_step["id"], "action": "undo"}, csrf)
check(st == 200 and lead_step["id"] in next(x for x in pc["scouts"] if x["id"] == who["id"])["done"]
      and lead_step["id"] not in next(x for x in pu["scouts"] if x["id"] == who["id"])["done"], "pricka av och ångra")
check(call(leader, "POST", f"/v1/bodies/{tkey}/program/progress",
           {"person_ids": [person], "step_id": lead_step["id"], "action": "complete"}, csrf)[0] == 400,
      "bara scouter i avdelningen kan prickas av")
check(call(reg, "POST", f"/v1/bodies/{tkey}/program/progress",
           {"person_ids": [who["id"]], "step_id": lead_step["id"], "action": "complete"}, csrf)[0] in (403, 404),
      "registrerare kan se men inte pricka av")
me_scout = login("Scout")
_, sme3, _ = call(me_scout, "GET", "/v1/me")
st, myp, _ = call(me_scout, "GET", f"/v1/people/{sme3['person_id']}/program")
openable = [x for x in (myp["open_steps"] or []) if x not in {p["step_id"] for p in myp["progress"]}]
check(st == 200 and myp["map"] and myp["can_report"] and myp["badges"] and openable,
      f"scouten ser sin karta: {sum(b['earned'] for b in myp['badges'])} märken, {len(myp['open_steps'])} öppna steg")
st, rep, _ = call(me_scout, "POST", f"/v1/people/{sme3['person_id']}/program/report", {"step_id": openable[0]}, csrf)
check(st == 200 and any(p["step_id"] == openable[0] and p["status"] == "pending" and p["source"] == "scout" for p in rep["progress"]),
      "scouten anmäler ett steg, som väntar på ledaren")
check(call(me_scout, "POST", f"/v1/people/{person}/program/report", {"step_id": openable[0]}, csrf)[0] in (403, 404),
      "scouten kan inte anmäla åt någon annan")
st, wd, _ = call(me_scout, "DELETE", f"/v1/people/{sme3['person_id']}/program/report/{openable[0]}", None, csrf)
check(st == 200 and not any(p["step_id"] == openable[0] for p in wd["progress"]), "scouten tar tillbaka sin anmälan")

# Modul E-postlistor (docs/moduler/epostlistor.md). Utskicken levereras till Mailpit (docker compose up -d mailpit).
def mailpit():
    try:
        with urllib.request.urlopen("http://127.0.0.1:8025/api/v1/messages?limit=200", timeout=2) as r:
            return json.loads(r.read())
    except OSError:
        return None


st, ml, _ = call(reg, "GET", f"/v1/bodies/{key}/mail/lists")
by_key = {x["key"]: x for x in ml} if st == 200 else {}
kar_leaders = next((x for x in ml if x["key"].endswith(":leaders") and x["key"].startswith("group:")), None) if st == 200 else None
check(st == 200 and kar_leaders and kar_leaders["address"].startswith("ledare@") and kar_leaders["recipients"] > 0
      and any(x["key"].startswith("troop:") and x["audience"] == "guardians" for x in ml),
      f"E-postlistor: {len(ml)} listor för kåren, t.ex. {kar_leaders and kar_leaders['address']} ({kar_leaders and kar_leaders['recipients']} mottagare)")
st, tl2, _ = call(leader, "GET", f"/v1/bodies/{tkey}/mail/lists")
tguard = next(x for x in tl2 if x["key"].endswith(":guardians"))
check(st == 200 and len(tl2) >= 3 and all(x["can_send"] for x in tl2) and "-vardnadshavare@" in tguard["address"],
      f"avdelningens listor: {', '.join(x['address'] for x in tl2[:3])}")
draft = {"lists": [tguard["key"]], "subject": "Hajk i helgen",
         "body": "# Hej {förnamn}!\n\n**{barnets_namn}** ska ha med:\n\n- Sovsäck\n- Matsäck\n\n<script>x</script>"}
st, pv, _ = call(leader, "POST", f"/v1/bodies/{tkey}/mail/preview", draft, csrf)
check(st == 200 and pv["recipients"] and pv["recipients"][0]["reasons"][0].startswith("Vårdnadshavare till")
      and "<strong>" in pv["html"] and "<script>" not in pv["html"] and "{barnets_namn}" not in pv["html"],
      f"förhandsvisning: {len(pv['recipients'])} vårdnadshavare, {len(pv['missing_email'])} utan e-post, fält ifyllda")
st, pv2, _ = call(leader, "POST", f"/v1/bodies/{tkey}/mail/preview", {**draft, "body": "Juni 150301-1234"}, csrf)
check(st == 200 and pv2["warnings"] and call(leader, "POST", f"/v1/bodies/{tkey}/mail/messages",
      {**draft, "body": "Juni 150301-1234"}, csrf)[0] == 400, "personnummer i texten ger varning och stoppas")
check(call(leader, "POST", f"/v1/bodies/{tkey}/mail/messages",
           {**draft, "attachments": [{"filename": "virus.exe", "data": base64.b64encode(b"MZ\x90\x00").decode()}]}, csrf)[0] == 400,
      "bilagor kontrolleras efter innehållet (program stoppas)")
pdf = base64.b64encode(b"%PDF-1.4\n% Packlista\n%%EOF\n").decode()
before = mailpit()
st, sent, _ = call(leader, "POST", f"/v1/bodies/{tkey}/mail/messages",
                   {**draft, "attachments": [{"filename": "packlista.pdf", "data": pdf}]}, csrf)
check(st == 201 and sent["recipient_count"] == len(pv["recipients"]) and sent["attachments"] == 1,
      f"utskick till {sent.get('recipient_count')} vårdnadshavare med en PDF")
if before is not None:
    t0 = time.time()
    while time.time() - t0 < 15:
        _, md3, _ = call(leader, "GET", f"/v1/mail/messages/{sent['id']}")
        if md3["summary"]["pending"] == 0:
            break
        time.sleep(0.2)
    after = mailpit()
    newest = [m for m in after["messages"] if m["Subject"] == "Hajk i helgen"]
    check(md3["summary"]["sent"] == sent["recipient_count"] and after["total"] - before["total"] >= sent["recipient_count"]
          and newest and newest[0]["Attachments"] == 1 and "via" in newest[0]["From"]["Name"],
          f"levererat till Mailpit: {md3['summary']['sent']} meddelanden på {(time.time() - t0) * 1000:.0f} ms, med bilaga")
else:
    print("HOPPAR ÖVER leverans till Mailpit (docker compose up -d mailpit)")
# Egen lista från ett urval i medlemslistan, med vårdnadshavare som målgrupp.
st, cl, _ = call(reg, "POST", f"/v1/bodies/{key}/mail/lists",
                 {"name": "Spårare – föräldrar", "query": "status=active&troop_type=sparare&leaders=false&sort=name", "audience": "guardians"}, csrf)
check(st == 201 and cl["kind"] == "custom" and cl["recipients"] > 0 and cl["address"].startswith("sparare-foraldrar@"),
      f"egen lista från ett urval: {cl.get('address')} ({cl.get('recipients')} vårdnadshavare)")
check(call(leader, "POST", f"/v1/bodies/{key}/mail/lists", {"name": "X", "query": "", "audience": "member"}, csrf)[0] in (403, 404),
      "avdelningsledaren kan inte skapa listor för kåren")
check(call(reg, "DELETE", f"/v1/mail/lists/{cl['key'].split(':')[1]}", None, csrf)[0] == 204, "egen lista borttagen")
# Arkivet: scouten får ett utskick till sin avdelnings scouter och ser det på Min profil.
arch_scout = login("Scout")
_, asme, _ = call(arch_scout, "GET", "/v1/me")
_, own_p, _ = call(arch_scout, "GET", f"/v1/people/{asme['person_id']}")
troop_scouts = next(x for x in ml if x["key"].endswith(":scouts") and x["owner_name"] == own_p["troop"]["name"])
st, s2, _ = call(reg, "POST", f"/v1/bodies/{key}/mail/messages",
                 {"lists": [troop_scouts["key"]], "subject": "Info till scouterna", "body": "Hej {förnamn}!"}, csrf)
st2, arch, _ = call(arch_scout, "GET", f"/v1/people/{asme['person_id']}/mail")
st3, amsg, _ = call(arch_scout, "GET", f"/v1/mail/messages/{s2['id']}")
check(st == 201 and st2 == 200 and any(a["id"] == s2["id"] for a in arch) and st3 == 200 and amsg["recipients"] is None
      and asme["name"].split()[0] in amsg["html"], "scouten ser utskicket i sitt arkiv, med sitt namn, men inte mottagarlistan")
check(call(arch_scout, "GET", f"/v1/mail/messages/{sent['id']}")[0] == 404 and call(arch_scout, "GET", f"/v1/bodies/{key}/mail/lists")[0] in (403, 404),
      "scouten ser inte andras utskick eller kårens listor")
check(any(t["module"] == "mailing_lists" for t in own_p["module_tabs"]), "fliken Utskick på Min profil")

# Modul Fakturering (docs/moduler/fakturering.md): avgifter, omgång, PDF, BgMax med Fritidskortet och returpost.
admin = login("Förbundsadministratör")
st, fees, _ = call(reg, "GET", f"/v1/bodies/{key}/billing/fees?term=VT2027")
check(st == 200 and {f["owner_kind"] for f in fees} == {"organisation", "district", "group"}
      and not any(f["can_edit"] for f in fees), f"avgifter VT 2027 på tre nivåer: {', '.join(sorted({f['label'] for f in fees}))}")
st, kf, _ = call(kar, "PUT", f"/v1/bodies/{key}/billing/fees", {"term": "HT2027", "label": "Båtförsäkring", "fee_group": None, "amount_ore": 2000}, csrf)
check(st == 200 and kf["owner_kind"] == "group" and call(kar, "PUT", f"/v1/bodies/{dkey}/billing/fees",
      {"term": "HT2027", "label": "X", "amount_ore": 1}, csrf)[0] in (403, 404), "kåren sätter sin egen avgift, men inte distriktets")
call(kar, "PUT", f"/v1/bodies/{key}/billing/fees", {"term": "HT2027", "label": "Båtförsäkring", "fee_group": None, "amount_ore": 0}, csrf)
st, pre, _ = call(reg, "GET", f"/v1/bodies/{key}/billing/preview?term=VT2027")
check(st == 200 and (pre["run"] or (pre["invoices"] and len(pre["by_owner"]) == 3)) and pre["total_ore"] == sum(i["total_ore"] for i in pre["invoices"])
      and pre["free"] > 0 and all(i["payer_name"] for i in pre["invoices"]),
      f"förhandsgranskning: {len(pre['invoices'])} fakturor, {pre['total_ore'] // 100} kr, {pre['free']} avgiftsfria, kanaler {pre['by_channel']}")
check(call(kar, "POST", f"/v1/bodies/{key}/billing/runs", {"term": "VT2027"}, csrf)[0] == 403, "bara kansliet skapar omgångar")
st, run, _ = call(admin, "POST", f"/v1/bodies/{key}/billing/runs", {"term": "VT2027"}, csrf)
if pre["run"] is None:
    check(st == 201 and run["invoice_count"] == len(pre["invoices"]) and run["total_ore"] == pre["total_ore"],
          f"omgången skapad: {run.get('invoice_count')} fakturor")
check(call(admin, "POST", f"/v1/bodies/{key}/billing/runs", {"term": "VT2027"}, csrf)[0] == 409, "omgången kan inte skapas två gånger")
st, invs, _ = call(reg, "GET", f"/v1/bodies/{key}/billing/invoices?term=VT2027")
check(st == 200 and invs and all(len(i["ocr"]) == 13 for i in invs), f"{len(invs)} fakturor med OCR")
req = urllib.request.Request(BASE + f"/v1/billing/invoices/{invs[0]['id']}/pdf")
with reg.open(req) as r:
    body_pdf = r.read()
    check(r.headers["content-type"] == "application/pdf" and body_pdf.startswith(b"%PDF-1.4") and b"Faktura" in body_pdf,
          f"fakturan som PDF ({len(body_pdf) // 1024} kB) med betal-QR och returkod")
st, demo, _ = call(admin, "POST", f"/v1/bodies/{key}/billing/demo-bgmax", None, csrf)
if st == 200:
    st, imp, _ = call(admin, "POST", "/v1/billing/bgmax", {"filename": demo["filename"], "content": demo["content"]}, csrf)
    fritid = [r for r in imp["rows"] if r["source"] == "fritidskortet"]
    check(st == 201 and imp["matched"] > 0 and imp["deviations"] >= 1 and imp["paid_invoices"] > 0,
          f"BgMax: {imp['payments']} betalningar, {imp['matched']} matchade, {imp['deviations']} avvikelse, {imp['paid_invoices']} fakturor betalda")
    check(call(admin, "POST", "/v1/billing/bgmax", {"filename": demo["filename"], "content": demo["content"]}, csrf)[0] == 409,
          "samma fil kan inte läsas in två gånger")
    if fritid:
        _, invs2, _ = call(reg, "GET", f"/v1/bodies/{key}/billing/invoices?term=VT2027")
        fk = next(i for i in invs2 if i["ocr"] == fritid[0]["reference"])
        check(fk["status"] == "paid" and len(fk["payments"]) == 2 and any("Fritidskortet" in p for p in fk["payments"]),
              f"Fritidskortet och vårdnadshavaren betalar tillsammans: {'; '.join(fk['payments'])}")
        _, fkp, _ = call(reg, "GET", f"/v1/people/{fk['person_id']}")
        check(any(f["term"] == "VT 2027" and f["status"] == "paid" for f in (fkp["fees"] or []))
              and any(t["module"] == "billing" for t in fkp["module_tabs"]),
              "betald faktura bekräftar terminen i kärnan och syns i personkortet")
check(call(kar, "POST", "/v1/billing/bgmax", {"filename": "x", "content": "x"}, csrf)[0] == 403, "bara kansliet läser in betalningar")
_, invs3, _ = call(reg, "GET", f"/v1/bodies/{key}/billing/invoices?term=VT2027")
letter = next((i for i in invs3 if i["status"] == "open" and i["channel"] == "post" and not i["returned_at"]), None)
if letter:
    st, scan, _ = call(admin, "POST", "/v1/billing/return-mail", {"code": letter["ocr"]}, csrf)
    _, rp, _ = call(reg, "GET", f"/v1/people/{letter['person_id']}")
    st2, again, _ = call(admin, "POST", "/v1/billing/return-mail", {"code": letter["ocr"]}, csrf)
    check(st == 201 and any(a["invalid_reason"] == "returpost" for a in rp["addresses"] or []) and st2 == 200 and again["already"],
          f"returpost för {scan.get('member')}: adressen markeras som felaktig i kärnan, andra skanningen känns igen")
    st3, _, _ = call(admin, "DELETE", f"/v1/billing/return-mail/{scan['id']}", None, csrf)
    _, rp2, _ = call(reg, "GET", f"/v1/people/{letter['person_id']}")
    check(st3 == 204 and not any(a["invalid_since"] for a in rp2["addresses"] or []), "ångrad skanning gör adressen giltig igen")
check(call(admin, "POST", "/v1/billing/return-mail", {"code": "SN2R:XXXX-XXXX"}, csrf)[0] == 404
      and call(admin, "POST", "/v1/billing/return-mail", {"code": "hej"}, csrf)[0] == 400, "okänd eller ogiltig kod")

# Modul Statsbidrag (docs/moduler/statsbidrag.md): kontroll per nivå, årsmöte med justering, ögonblicksbild och ansökan.
st, sg, _ = call(kar, "GET", f"/v1/bodies/{key}/state-grant?year=2026")
lv = {l["level"]: l for l in sg["levels"]} if st == 200 else {}
check(st == 200 and set(lv) == {"group", "troop", "patrol"} and lv["group"]["passing"] == 1 and lv["patrol"]["associations"]
      and all(a["check"]["problems"] or a["check"]["ok"] for l in sg["levels"] for a in l["associations"]),
      "statsbidrag 2026: " + ", ".join(f"{l['label']} {l['passing']}/{len(l['associations'])} godkända ({l['estimate_ore'] // 100} kr)" for l in sg["levels"]))
failing = next((a for a in lv["patrol"]["associations"] if not a["check"]["ok"]), None)
check(failing is None or failing["check"]["problems"][0], f"förklaring: {failing and failing['name']}: {failing and '; '.join(failing['check']['problems'])}")
check(call(leader, "PUT", f"/v1/bodies/{key}/state-grant/level", {"year": 2026, "level": "patrol"}, csrf)[0] in (403, 404),
      "avdelningsledaren kan inte välja nivå")
if sg["application"] is None:
    st, sg2, _ = call(kar, "PUT", f"/v1/bodies/{key}/state-grant/level", {"year": 2026, "level": "group"}, csrf)
    check(st == 200 and sg2["level"] == "group" and sg2["level_chosen"], "kåren väljer kårnivå")
st, am, _ = call(kar, "GET", f"/v1/bodies/{key}/annual-meeting?year=2026")
if am["status"] != "signed":
    ids = [m["id"] for m in am["members"]]
    body = {"year": 2026, "held_on": "2026-12-01", "present": ids[:8], "chair_id": ids[0], "secretary_id": ids[1],
            "adjuster_ids": [ids[2], ids[3]], "bylaws_accepted": True, "elections": {"leader": ids[4], "vice": ids[5], "auditor": ids[6]},
            "report": am["report"] or "Verksamheten har pågått hela året.", "audit": "Revisorn tillstyrker ansvarsfrihet.", "decisions": ""}
    check(call(kar, "POST", f"/v1/bodies/{key}/annual-meeting/sign", {"year": 2026}, csrf)[0] == 400 or am["id"],
          "ett protokoll som inte är sparat kan inte justeras")
    st, am, _ = call(kar, "PUT", f"/v1/bodies/{key}/annual-meeting", body, csrf)
    check(st == 200 and am["status"] == "draft" and am["present"] == ids[:8], "årsmötet sparas stegvis")
    st, am, _ = call(kar, "POST", f"/v1/bodies/{key}/annual-meeting/sign", {"year": 2026}, csrf)
    check(st == 200 and am["status"] == "signed" and len(am["signatures"][0]["hash"]) == 64,
          f"protokollet justeras med ScoutID (SHA-256 {am['signatures'][0]['hash'][:12]}…)")
    check(call(kar, "PUT", f"/v1/bodies/{key}/annual-meeting", body, csrf)[0] == 409, "ett justerat protokoll kan inte ändras")
with kar.open(urllib.request.Request(BASE + f"/v1/bodies/{key}/annual-meeting/protocol?year=2026")) as r:
    check(r.headers["content-type"] == "application/pdf" and r.read().startswith(b"%PDF"), "protokollet som PDF")
st, tam, _ = call(leader, "GET", f"/v1/bodies/{tkey}/annual-meeting?year=2026")
check(st == 200 and tam["can_edit"] == (tam["status"] != "signed") and "möten" in (tam["report"] or "möten"),
      f"avdelningens årsmöte, förifylld redovisning: {tam['report'][:70]}")
st, sg3, _ = call(kar, "POST", f"/v1/bodies/{key}/state-grant/snapshot", {"year": 2026}, csrf)
check(st in (200, 409) and call(kar, "GET", f"/v1/bodies/{key}/state-grant?year=2026")[1]["snapshot_taken_at"],
      "ögonblicksbilden tas en gång och är sedan låst")
st, sub, _ = call(kar, "POST", f"/v1/bodies/{key}/state-grant/submit", {"year": 2026}, csrf)
_, sg4, _ = call(kar, "GET", f"/v1/bodies/{key}/state-grant?year=2026")
check(st in (200, 409) and sg4["application"] and sg4["application"]["status"] == "submitted",
      f"ansökan inskickad: {sg4['application'] and sg4['application']['associations']} förening, {sg4['application'] and sg4['application']['estimate_ore'] // 100} kr uppskattat")

# Modul Aktiviteter (docs/moduler/aktiviteter.md): Mina, För dig och Alla, anmälan, väntelista och avbokning.
act_scout = login("Scout")
_, ame, _ = call(act_scout, "GET", "/v1/me")
st, fy, _ = call(act_scout, "GET", "/v1/activities?tab=for_you")
names = {a["name"] for a in fy}
check(st == 200 and {"Vintervandring i fjällen", "Kårens julavslutning"} <= names and "Trygga möten för ledare" not in names
      and "Spårarhajk med övernattning" not in names, f"För dig (utmanare): {', '.join(sorted(names))}")
_, lfy, _ = call(leader, "GET", "/v1/activities?tab=for_you")
_, lall, _ = call(leader, "GET", "/v1/activities?tab=all")
check("Trygga möten för ledare" in {a["name"] for a in lfy} and "Spårarhajk med övernattning" in {a["name"] for a in lall}
      and not any(a["is_past"] for a in lall), "ledaren får ledarkursen under För dig, och avdelningens hajk under Alla")
winter = next(a for a in fy if a["name"] == "Vintervandring i fjällen")
check(winter["places_left"] == 0 and winter["waitlist"] >= 2 and winter["organizer"]["kind"] == "district"
      and winter["closes_in_days"] is not None, f"fullt läger: {winter['registered']} anmälda, {winter['waitlist']} på väntelistan, stänger om {winter['closes_in_days']} dagar")
st, wd, _ = call(act_scout, "POST", f"/v1/activities/{winter['id']}/registrations", {"person_id": ame["person_id"], "food": "Glutenfri"}, csrf)
me_reg = next((m for m in wd["mine"] if m["person_id"] == ame["person_id"]), None) if st == 200 else None
check(st == 200 and me_reg and me_reg["status"] == "waitlist" and me_reg["waitlist_position"] >= 3,
      f"anmälan till fullt läger hamnar på väntelistan (plats {me_reg and me_reg['waitlist_position']})")
st, mine, _ = call(act_scout, "GET", "/v1/activities?tab=mine")
check(st == 200 and any(a["id"] == winter["id"] for a in mine), "Mina visar det jag är anmäld till")
check(call(act_scout, "DELETE", f"/v1/activities/{winter['id']}/registrations/{ame['person_id']}", None, csrf)[0] == 200,
      "scouten avanmäler sig själv")
check(call(act_scout, "GET", f"/v1/activities/{winter['id']}/participants")[0] == 404, "scouten ser inte deltagarlistan")
# Väntelistan flyttas upp och avbokningsregeln räknas: kåren ordnar ett arrangemang med en plats.
from datetime import datetime, timedelta, timezone
now = datetime.now(timezone.utc)
iso = lambda d: d.isoformat().replace("+00:00", "Z")
st, ev, _ = call(kar, "POST", f"/v1/bodies/{key}/activities", {
    "name": "Rökprov: styrelsemiddag", "kind": "event", "starts_at": iso(now + timedelta(days=20)), "ends_at": iso(now + timedelta(days=20, hours=3)),
    "closes_at": iso(now + timedelta(days=10)), "capacity": 1, "fee_ore": 10000,
    "cancellation": [{"from": (now - timedelta(days=1)).date().isoformat(), "fee_pct": 50}],
    "sessions": [{"name": "Middag", "starts_at": iso(now + timedelta(days=20)), "ends_at": iso(now + timedelta(days=20, hours=2)), "capacity": 5}]}, csrf)
check(st == 201 and len(ev["cancellation"]) == 1 and ev["cancellation"][0].endswith(": 50 % av avgiften") and ev["sessions"],
      f"kåren skapar ett arrangemang med pass och avbokningsregel: {ev.get('cancellation')}")
_, kme, _ = call(kar, "GET", "/v1/me")
call(kar, "POST", f"/v1/activities/{ev['id']}/registrations", {"person_id": kme["person_id"], "session_ids": [ev["sessions"][0]["id"]]}, csrf)
st, ev2, _ = call(act_scout, "POST", f"/v1/activities/{ev['id']}/registrations", {"person_id": ame["person_id"]}, csrf)
check(st == 200 and ev2["mine"][0]["status"] == "waitlist", "andra anmälan hamnar på väntelistan")
call(kar, "DELETE", f"/v1/activities/{ev['id']}/registrations/{kme['person_id']}", None, csrf)
_, ev3, _ = call(act_scout, "GET", f"/v1/activities/{ev['id']}")
_, parts, _ = call(kar, "GET", f"/v1/activities/{ev['id']}/participants")
cancelled = next(p for p in parts if p["person_id"] == kme["person_id"])
check(ev3["mine"][0]["status"] == "registered" and cancelled["status"] == "cancelled" and cancelled["cancel_fee_ore"] == 5000,
      "avanmälan flyttar upp väntelistan, och avbokningsavgiften blir 50 %")
st = call(kar, "PUT", f"/v1/activities/{ev['id']}/participants/{ame['person_id']}/check-in", {"checked_in": True}, csrf)[0]
_, parts2, _ = call(kar, "GET", f"/v1/activities/{ev['id']}/participants")
check(st == 204 and next(p for p in parts2 if p["person_id"] == ame["person_id"])["checked_in_at"], "arrangören checkar in på plats")
check(call(act_scout, "POST", f"/v1/bodies/{key}/activities", {"name": "x", "kind": "event", "starts_at": iso(now), "ends_at": iso(now),
      "closes_at": iso(now)}, csrf)[0] in (403, 404), "scouten kan inte skapa arrangemang")
_, own_card2, _ = call(act_scout, "GET", f"/v1/people/{ame['person_id']}")
check(any(t["module"] == "activities" for t in own_card2["module_tabs"]), "fliken Arrangemang på Min profil")

scout = login("Scout")
st, sme, _ = call(scout, "GET", "/v1/me")
check(st == 200 and not sme["contexts"], "scout utan roll har inga kontexter")
st, own, _ = call(scout, "GET", f"/v1/people/{sme['person_id']}")
check(st == 200 and own["fees"] is not None and own["contact"] is not None and own["note"] is None,
      "scout ser sin egen profil inkl. egna avgifter, men inte interna anteckningar")
check(call(scout, "GET", f"/v1/bodies/{group_id}/members")[0] == 404, "scout kan inte lista medlemmar")
st, slog, _ = call(scout, "GET", f"/v1/people/{sme['person_id']}/audit")
check(st == 200 and isinstance(slog["entries"], list) and call(scout, "GET", f"/v1/people/{person}/audit")[0] == 404,
      f"scout ser vem som har sett hens uppgifter ({slog['views_by_others']} visningar), men inte andras logg")
st, out, _ = call(scout, "POST", "/auth/logout", None, {"x-sn-csrf": "1"})
check(st == 200 and out["logout_url"] is None and call(scout, "GET", "/v1/me")[0] == 401,
      "utloggning tar bort sessionen (personas: ingen ScoutID-utloggning)")

# Inloggning via ScoutID (OIDC). Hela flödet med Keycloak prövas i webbläsaren; här kontrolleras
# att servern startar flödet korrekt och avvisar felaktiga återkomster.
class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def location(op, path):
    try:
        op.open(BASE + path)
    except urllib.error.HTTPError as e:
        return e.code, e.headers.get("location") or "", e.headers.get_all("set-cookie") or []
    return 200, "", []


nr = urllib.request.build_opener(NoRedirect, urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
st, cfg, _ = call(anon, "GET", "/auth/config")
if st == 200 and cfg["scoutid"]:
    code, loc, cookies = location(nr, "/auth/login?return_to=/kar/1001")
    check(code == 303 and "code_challenge_method=S256" in loc and "nonce=" in loc and "state=" in loc
          and any(c.startswith("sn_oidc=") and "HttpOnly" in c for c in cookies),
          "ScoutID-inloggning startar med PKCE, state och nonce (state-cookie HttpOnly)")
    code, loc, _ = location(nr, "/auth/callback?code=fejk&state=fel")
    check(code == 303 and loc == "/login?fel=ogiltig", "återkomst med fel state avvisas")
    code, loc, _ = location(nr, "/auth/callback?error=access_denied&state=x")
    check(code == 303 and loc == "/login?fel=avbruten", "avbruten inloggning i ScoutID hanteras")
else:
    print("HOPPAR ÖVER ScoutID-kontroller (Keycloak körs inte: docker compose up -d keycloak)")

st, spec, _ = call(anon, "GET", "/openapi.json")
check(st == 200 and len(spec["paths"]) >= 8
      and {"attendance", "grants", "statistics", "integrations", "modules"} <= {t["name"] for t in spec["tags"]},
      f"OpenAPI: {len(spec['paths'])} sökvägar, modulerna har egna taggar")
check(call(anon, "GET", "/docs")[0] == 200, "API-dokumentation (Scalar) på /docs")

print("\nALLA OK" if ok else "\nNÅGOT FALLERADE")
sys.exit(0 if ok else 1)
