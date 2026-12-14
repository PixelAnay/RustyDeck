'use strict';
// Minimal RustyDeck plugin SDK for Node 14+ (process provider, JSON-RPC over stdio, one JSON object per line).
//
//   const { Plugin } = require('./rustydeck-plugin');
//   const plugin = new Plugin();
//   plugin.onDemand((topic, everyMs) => { if (everyMs !== null) plugin.publish(topic, { hello: 'world' }); });
//   plugin.onAct(async (action, args) => ({ done: action }));   // return data, or throw to report an error
//   plugin.run();

const readline = require('readline');

class Plugin {
  constructor() {
    this.settings = {};
    this.secrets = {};
    this.host = {};
    this.handlers = {};
  }

  onInitialize(fn) { this.handlers.init = fn; }
  onDemand(fn) { this.handlers.demand = fn; }
  onAct(fn) { this.handlers.act = fn; }
  onShutdown(fn) { this.handlers.shutdown = fn; }

  send(method, params) {
    process.stdout.write(JSON.stringify({ jsonrpc: '2.0', method, params }) + '\n');
  }

  publish(topic, value) { this.send('publish', { topic, value }); }
  unavailable(topic, reason) { this.send('unavailable', { topic, reason }); }
  log(message, level = 'info') { this.send('log', { level, message }); }
  notify(title, text, level = 'info') { this.send('notify', { title, text, level }); }

  run() {
    const rl = readline.createInterface({ input: process.stdin });
    rl.on('line', async (line) => {
      let msg;
      try { msg = JSON.parse(line); } catch (e) { return; }
      const params = msg.params || {};
      if (msg.method === 'initialize') {
        this.settings = params.settings || {};
        this.secrets = params.secrets || {};
        this.host = params.host || {};
        if (this.handlers.init) this.handlers.init(params);
      } else if (msg.method === 'demand' && this.handlers.demand) {
        this.handlers.demand(params.topic, params.every === undefined ? null : params.every);
      } else if (msg.method === 'act') {
        const reply = { id: params.id };
        try {
          if (!this.handlers.act) throw new Error('this plugin has no actions');
          reply.data = await this.handlers.act(params.action, params.args);
          reply.ok = true;
        } catch (e) {
          reply.ok = false;
          reply.error = String(e && e.message ? e.message : e);
        }
        this.send('result', reply);
      } else if (msg.method === 'shutdown') {
        if (this.handlers.shutdown) this.handlers.shutdown();
        process.exit(0);
      }
    });
  }
}

module.exports = { Plugin };
