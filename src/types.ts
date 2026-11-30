/** 库里有、但存的数据读不出来的一条记录：只能删除，原始数据保持不动。 */
export interface UnreadableEntry {
  id: string;
  name: string;
  /** 后端的解析错误，点名是哪一列 */
  error: string;
}

export * from "./types/providers";
export * from "./types/settings";
export * from "./types/sessions";
export * from "./types/mcp";
export * from "./types/agent-config";
