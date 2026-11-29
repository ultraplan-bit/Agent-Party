import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import {
  readAuthOpenBrowser,
  useAuthOpenBrowser,
  writeAuthOpenBrowser,
} from "@/lib/authLoginLink";

describe("authLoginLink", () => {
  afterEach(() => {
    window.localStorage.removeItem("agent-party.authCenter.openBrowser");
  });

  it("opens the browser by default and remembers when it is turned off", () => {
    expect(readAuthOpenBrowser()).toBe(true);
    const { result } = renderHook(() => useAuthOpenBrowser());
    expect(result.current).toBe(true);

    act(() => writeAuthOpenBrowser(false));
    expect(result.current).toBe(false);
    expect(readAuthOpenBrowser()).toBe(false);

    act(() => writeAuthOpenBrowser(true));
    expect(result.current).toBe(true);
    expect(
      window.localStorage.getItem("agent-party.authCenter.openBrowser"),
    ).toBeNull();
  });
});
