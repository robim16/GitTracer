import { tauriClient } from '../services/tauriClient';
import {
  RepoSessionController,
  type RepoSessionSnapshot,
} from './repoSessionController';

const controller = new RepoSessionController(tauriClient);

export function getRepoSessionController(): RepoSessionController {
  return controller;
}

export function createReactiveRepoSession() {
  let state = $state<RepoSessionSnapshot>(controller.getSnapshot());
  const unsubscribe = controller.subscribe((next) => {
    state = next;
  });

  return {
    get value(): RepoSessionSnapshot {
      return state;
    },
    controller,
    destroy: unsubscribe,
  };
}
