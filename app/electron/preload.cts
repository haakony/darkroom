import { contextBridge, ipcRenderer } from "electron";

contextBridge.exposeInMainWorld("nr", {
  pickFolders: (): Promise<string[]> => ipcRenderer.invoke("nr:pick-folder"),
  pickFile: (): Promise<string | null> => ipcRenderer.invoke("nr:pick-file"),
  reveal: (p: string): Promise<void> => ipcRenderer.invoke("nr:reveal", p),
});
