import { createSignal, createMemo, createRoot, createResource, createEffect, batch, on, observable, from, type Accessor } from '@pocketjs/native-reactivity';
import { createStore, produce, reconcile, type Store } from '@pocketjs/native-reactivity/store';
createRoot(dispose => {
  const [value, set] = createSignal({ count: 1 });
  const doubled: Accessor<number> = createMemo(() => value().count * 2);
  set(previous => ({ count: previous.count + 1 }));
  createEffect(on(doubled, value => value.toFixed(2)));
  const [resource] = createResource(doubled, async key => ({ key }));
  const [store, setStore] = createStore({ items: [{ id: 1, count: 0 }] });
  const typed: Store<{ items: { id: number; count: number }[] }> = store;
  batch(() => setStore(produce(draft => { draft.items[0].count++; })));
  setStore('items', reconcile([{ id: 1, count: 2 }]));
  const subscription = observable(doubled).subscribe(value => value.toFixed());
  const external: Accessor<number> = from(set => { set(1); return () => {}; }, 0);
  // @ts-expect-error signal setters preserve the value type
  set('invalid');
  // @ts-expect-error store paths preserve leaf types
  setStore('items', 0, 'count', 'invalid');
  void [resource, typed, external]; subscription.unsubscribe(); dispose();
});
