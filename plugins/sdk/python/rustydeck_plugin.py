"""Minimal RustyDeck plugin SDK for Python 3.8+ (process provider, JSON-RPC over stdio, one JSON object per line).

Usage:

    from rustydeck_plugin import Plugin
    plugin = Plugin()

    @plugin.on_demand
    def demand(topic, every_ms):          # every_ms is None when nobody watches the topic any more
        if every_ms is not None:
            plugin.publish(topic, {"hello": "world"})

    @plugin.on_act
    def act(action, args):                # return data, or raise to report an error
        return {"done": action}

    plugin.run()
"""
import json
import sys


class Plugin:
    def __init__(self):
        self.settings = {}
        self.secrets = {}
        self.host = {}
        self._init = None
        self._demand = None
        self._act = None
        self._shutdown = None

    def on_initialize(self, fn):
        self._init = fn
        return fn

    def on_demand(self, fn):
        self._demand = fn
        return fn

    def on_act(self, fn):
        self._act = fn
        return fn

    def on_shutdown(self, fn):
        self._shutdown = fn
        return fn

    def _send(self, method, params):
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "method": method, "params": params}) + "\n")
        sys.stdout.flush()

    def publish(self, topic, value):
        self._send("publish", {"topic": topic, "value": value})

    def unavailable(self, topic, reason):
        self._send("unavailable", {"topic": topic, "reason": reason})

    def log(self, message, level="info"):
        self._send("log", {"level": level, "message": message})

    def notify(self, title, text, level="info"):
        self._send("notify", {"title": title, "text": text, "level": level})

    def run(self):
        for line in sys.stdin:
            try:
                msg = json.loads(line)
            except ValueError:
                continue
            method, params = msg.get("method"), msg.get("params") or {}
            if method == "initialize":
                self.settings = params.get("settings", {})
                self.secrets = params.get("secrets", {})
                self.host = params.get("host", {})
                if self._init:
                    self._init(params)
            elif method == "demand" and self._demand:
                self._demand(params.get("topic"), params.get("every"))
            elif method == "act":
                self._run_act(params)
            elif method == "shutdown":
                if self._shutdown:
                    self._shutdown()
                return

    def _run_act(self, params):
        reply = {"id": params.get("id")}
        try:
            if not self._act:
                raise RuntimeError("this plugin has no actions")
            reply["data"] = self._act(params.get("action"), params.get("args"))
            reply["ok"] = True
        except Exception as e:  # report to the agent instead of dying
            reply["ok"] = False
            reply["error"] = str(e)
        self._send("result", reply)
