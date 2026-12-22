// Typed Promise Web Worker & Node `worker_threads` client for Stratyx (`U7`).

export class ValidationError extends Error {
  constructor(message, issues) {
    super(message);
    this.name = 'ValidationError';
    this.issues = issues;
  }
}

export { ValidationError as StratyxValidationError };

export class StratyxWorkerClient {
  #worker;
  #isNodeWorker;
  #nextId = 1;
  #pending = new Map();

  constructor(worker, isNodeWorker = false) {
    this.#worker = worker;
    this.#isNodeWorker = isNodeWorker;

    const onMessage = (raw) => {
      const msg = isNodeWorker ? raw : raw?.data;
      const entry = this.#pending.get(msg?.id);
      if (!entry) return;
      this.#pending.delete(msg.id);
      if (msg.ok) {
        entry.resolve(msg.result);
      } else if (Array.isArray(msg.error?.issues)) {
        entry.reject(new ValidationError(msg.error.message, msg.error.issues));
      } else {
        entry.reject(new Error(msg.error?.message ?? 'Stratyx worker failure'));
      }
    };

    const onError = (err) => {
      for (const entry of this.#pending.values()) {
        entry.reject(err instanceof Error ? err : new Error(String(err)));
      }
      this.#pending.clear();
    };

    if (isNodeWorker) {
      worker.on('message', onMessage);
      worker.on('error', onError);
    } else {
      worker.addEventListener('message', onMessage);
      worker.addEventListener('error', onError);
    }
  }

  static async create(workerUrl) {
    const isNode = typeof process !== 'undefined' && Boolean(process.versions?.node);
    if (isNode) {
      const { Worker: NodeWorker } = await import('node:worker_threads');
      const url = workerUrl ?? new URL('./worker.js', import.meta.url);
      return new StratyxWorkerClient(new NodeWorker(url), true);
    }
    const url = workerUrl ?? new URL('./worker.js', import.meta.url);
    return new StratyxWorkerClient(new Worker(url, { type: 'module' }), false);
  }

  request(method, params = {}, transfer = []) {
    const id = this.#nextId++;
    return new Promise((resolve, reject) => {
      this.#pending.set(id, { resolve, reject });
      this.#worker.postMessage({ id, method, params }, transfer);
    });
  }

  version() {
    return this.request('version');
  }

  replayL3(params) {
    return this.request('replayL3', params);
  }

  compareExecution(params) {
    return this.request('compareExecution', params);
  }

  solveBasketExecution(params) {
    return this.request('solveBasketExecution', params);
  }

  backtestWeights(params) {
    const transfer =
      params?.weights instanceof Float64Array && params?.transferWeights
        ? [params.weights.buffer]
        : [];
    return this.request('backtestWeights', params, transfer);
  }

  backtestTournament(params) {
    return this.request('backtestTournament', params);
  }

  walkForward(params) {
    return this.request('walkForward', params);
  }

  evaluateTca(params = {}) {
    return this.request('evaluateTca', params);
  }

  almgrenChriss(params) {
    return this.request('almgrenChriss', params);
  }

  async terminate() {
    if (this.#isNodeWorker) {
      await this.#worker.terminate();
    } else {
      this.#worker.terminate();
    }
  }
}
