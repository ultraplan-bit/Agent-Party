import { AddProviderDialog } from "@/components/providers/AddProviderDialog";
import { useAddProviderMutation } from "@/lib/query/mutations";
import type { ProfileScope } from "@/lib/api/profiles";
import type { Provider } from "@/types";

export default function ProfileAddProvider({
  scope,
  onClose,
  onAdded,
}: {
  scope: ProfileScope;
  onClose: () => void;
  onAdded: (provider: Provider) => void;
}) {
  const add = useAddProviderMutation(scope);
  return (
    <AddProviderDialog
      open
      appId={scope}
      modeView="direct"
      allowUniversal={false}
      allowImmediateActivate={false}
      presentation="dialog"
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      onSubmit={async (input) => {
        const provider = await add.mutateAsync({
          ...input,
          addToLive: false,
          ...(scope !== "claude-desktop"
            ? { editorSave: { base: {}, connectionOnly: true } }
            : {}),
        });
        onAdded(provider);
      }}
    />
  );
}
