import { useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ProfileBehaviorSection } from "@/components/profiles/sections/ProfileBehaviorSection";
import {
  changePermission,
  readPermissionFields,
} from "@/components/profiles/profilePermissions";
import type { ProfileConfig, ProfileScope } from "@/lib/api/profiles";

vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="source"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

function Draft({
  scope,
  nativeConfig,
}: {
  scope: ProfileScope;
  nativeConfig: string;
}) {
  const [config, setConfig] = useState<ProfileConfig>({
    nativeConfig,
    modelSettings: {},
    model: "",
    modelCatalog: null,
    providerId: null,
    mcpIds: [],
    skillIds: [],
    promptId: null,
  });
  return (
    <ProfileBehaviorSection
      hidden={false}
      scope={scope}
      config={config}
      setConfig={setConfig}
    />
  );
}

describe("Profile permission controls", () => {
  it("synchronizes TOML in both directions and keeps comments and nested keys", async () => {
    const suffix = "[worker]\nsandbox_mode = 'workspace-write'\n";
    render(
      <Draft
        scope="codex"
        nativeConfig={"sandbox_mode = 'read-only' # local\n" + suffix}
      />,
    );
    const control = screen.getByRole("combobox", {
      name: "guidedPermissions.sandbox_mode",
    });
    const source = screen.getByLabelText("source");
    expect(control).toHaveTextContent("guidedPermissions.read");
    fireEvent.click(control);
    fireEvent.click(
      await screen.findByRole("option", {
        name: "guidedPermissions.write",
      }),
    );
    expect(source).toHaveValue(
      "sandbox_mode = 'workspace-write' # local\n" + suffix,
    );
    fireEvent.click(control);
    fireEvent.click(
      await screen.findByRole("option", {
        name: "guidedPermissions.inherit",
      }),
    );
    expect(source).toHaveValue("# local\n" + suffix);
    fireEvent.change(source, {
      target: { value: "approval_policy = 'untrusted'" },
    });
    expect(
      screen.getByRole("combobox", {
        name: "guidedPermissions.approval_policy",
      }),
    ).toHaveTextContent("guidedPermissions.ask");
    fireEvent.change(source, { target: { value: "[broken" } });
    expect(control).toBeDisabled();
  });
  it("edits Claude permissions while preserving rules, hooks, and unrelated values", async () => {
    const root = { permissions: { allow: ["Read"] }, hooks: {}, other: "A B" };
    render(<Draft scope="claude" nativeConfig={JSON.stringify(root)} />);
    const mode = screen.getByRole("combobox", {
      name: "guidedPermissions.defaultMode",
    });
    expect(mode).toHaveTextContent("guidedPermissions.inherit");
    fireEvent.click(mode);
    fireEvent.click(
      await screen.findByRole("option", {
        name: "guidedPermissions.plan",
      }),
    );
    const source = screen.getByLabelText("source") as HTMLTextAreaElement;
    expect(JSON.parse(source.value)).toEqual({
      ...root,
      permissions: { ...root.permissions, defaultMode: "plan" },
    });
    fireEvent.click(mode);
    fireEvent.click(
      await screen.findByRole("option", {
        name: "guidedPermissions.inherit",
      }),
    );
    expect(JSON.parse(source.value)).toEqual(root);
    expect(readPermissionFields("claude-desktop", "{}")).toEqual([]);
  });
  it.each([
    '{"permissions":{"defaultMode":"custom"}}',
    '{"permissions":[]}',
    '{"x":1,"x":2}',
    '{"n":999999999999999999999}',
    "{bad",
  ])("keeps custom or unsafe JSON intact %s", (source) => {
    expect(changePermission("claude", source, "defaultMode", "default")).toBe(
      source,
    );
  });
  it("avoids overwriting granular approval rules, new permission profiles and multi-line strings", () => {
    const granular = "approval_policy = { granular = { rules = true } }";
    expect(
      changePermission("codex", granular, "approval_policy", "on-request"),
    ).toBe(granular);
    const custom = 'default_permissions = "custom"';
    expect(
      changePermission("codex", custom, "sandbox_mode", "workspace-write"),
    ).toBe(custom);
    const multiline = "message='''\nsandbox_mode = 'read-only'\n'''";
    expect(
      changePermission("codex", multiline, "sandbox_mode", "workspace-write"),
    ).toBe('sandbox_mode = "workspace-write"\n' + multiline);
  });
});
