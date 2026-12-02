import { contextBridge, ipcRenderer } from "electron";

contextBridge.exposeInMainWorld("nr", {
  pickFolders: (): Promise<string[]> => ipcRenderer.invoke("nr:pick-folder"),
  reveal: (p: string): Promise<void> => ipcRenderer.invoke("nr:reveal", p),
});
