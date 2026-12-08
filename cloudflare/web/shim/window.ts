const win = {
  setTitle: async (t: string) => { document.title = t; },
  onCloseRequested: async () => () => {},
  onFocusChanged: async () => () => {},
  onResized: async () => () => {},
  onDragDropEvent: async () => () => {},
  isFullscreen: async () => false,
  isMaximized: async () => false,
  setFullscreen: async () => {},
  minimize: async () => {},
  toggleMaximize: async () => {},
  close: async () => {},
  startDragging: async () => {},
  setFocus: async () => {},
  show: async () => {},
  setTheme: async () => {},
};
export const getCurrentWindow = () => win;
