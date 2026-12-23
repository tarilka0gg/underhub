#!/usr/bin/env python3
"""Checks the requests `cargo test crawl` wrote down against GitHub's own
descriptions of its API: every path, method, field, value and GraphQL query.

    pip install graphql-core jsonschema
    curl -LO https://raw.githubusercontent.com/github/rest-api-description/main/descriptions/api.github.com/api.github.com.json
    curl -LO https://docs.github.com/public/fpt/schema.docs.graphql
    tools/check-requests.py target/requests.jsonl api.github.com.json schema.docs.graphql
"""
import collections
import json
import re
import sys

import graphql
import jsonschema

requests, api, schema = sys.argv[1:4]
api = json.load(open(api))
schema = graphql.build_schema(open(schema).read(), assume_valid=True)


def deref(x):
    while "$ref" in x:
        node = api
        for p in x["$ref"][2:].split("/"):
            node = node[p.replace("~1", "/")]
        x = node
    return x


paths = []
for path, ways in api["paths"].items():
    # a literal part wins over a named one; {path} may hold slashes
    rx = re.escape(path).replace(r"\{", "{").replace(r"\}", "}")
    rx = re.sub(r"\{(path|ref|basehead)\}", ".+", rx)
    rx = re.sub(r"\{[^}]+\}", "[^/]+", rx)
    paths.append((path.count("{"), re.compile("^" + rx + "$"), path, ways))
paths.sort(key=lambda p: (p[0], -len(p[2])))


def names(s):
    s = deref(s)
    out = dict(s.get("properties", {}))
    for k in ("oneOf", "anyOf", "allOf"):
        for x in s.get(k, []):
            out |= names(x)
    return out


def rest(r):
    path = "/" + r["path"].split("?")[0]
    if r["path"].startswith("https://uploads.github.com/"):
        return
    hits = [p for p in paths if p[1].match(path)]
    if not hits:
        yield f"no such address: {path}"
        return
    hit = next((h for h in hits if r["method"].lower() in h[3]), None)
    if not hit:
        yield f"{path} knows no {r['method']} ({' '.join(hits[0][3])})"
        return
    op = hit[3][r["method"].lower()]
    want = deref(op.get("requestBody", {})).get("content", {}).get("application/json", {}).get("schema")
    body = r["body"]
    if want is None:
        if body:
            yield f"{hit[2]} takes no body, got {body}"
        return
    if not body:
        need = deref(want).get("required")
        if need:
            yield f"{hit[2]} needs {need}"
        return
    known = names(want)
    if isinstance(body, dict) and known:
        for k in body:
            if k not in known:
                yield f"{hit[2]} knows no field {k!r}"
    v = jsonschema.Draft202012Validator({**want, "components": api["components"]})
    for e in v.iter_errors(body):
        # OpenAPI 3.0 writes "or null" its own way
        if e.instance is None and (e.schema.get("nullable") if isinstance(e.schema, dict) else False):
            continue
        yield f"{hit[2]} {'/'.join(map(str, e.path))}: {e.message[:200]}"


docs = {}


def gql(r):
    q = r["body"].get("query", "")
    if q not in docs:
        try:
            doc = graphql.parse(q)
        except graphql.GraphQLError as e:
            docs[q] = (None, [f"{e.message}: {q[:80]}"])
        else:
            # GitHub answers these although the two kinds of state differ
            docs[q] = (doc, [e.message for e in graphql.validate(schema, doc) if "'IssueState!' and" not in e.message])
    doc, bad = docs[q]
    yield from (f"{b} | {q[:70]}" for b in bad)
    if doc and not bad:
        for d in doc.definitions:
            if isinstance(d, graphql.OperationDefinitionNode):
                got = graphql.execution.values.get_variable_values(schema, d.variable_definitions or [], r["body"].get("variables") or {})
                if isinstance(got, list):
                    yield from (f"{e.message[:200]} | {q[:70]}" for e in got)


faults = collections.OrderedDict()
used = collections.Counter()
for line in open(requests):
    x = json.loads(line)
    r = x["req"]
    g = r["path"] == "graphql"
    used["graphql" if g else r["method"]] += 1
    for f in gql(r) if g else rest(r):
        faults.setdefault(f, []).append(f"{x['page']} · {x['label']}")
for f, where in faults.items():
    print(f"BAD {f}\n      {where[0]}" + (f" and {len(where) - 1} more" if len(where) > 1 else ""))
print(f"{sum(used.values())} requests ({', '.join(f'{k} {v}' for k, v in used.items())}), {len(faults)} faults")
sys.exit(bool(faults))
