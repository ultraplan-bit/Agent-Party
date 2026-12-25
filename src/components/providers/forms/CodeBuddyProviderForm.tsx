import { WorkBuddyProviderForm } from "./WorkBuddyProviderForm";
import type { ProviderFormProps } from "./providerFormTypes";

export function CodeBuddyProviderForm(props: ProviderFormProps) {
  return <WorkBuddyProviderForm {...props} appId="codebuddy" />;
}
