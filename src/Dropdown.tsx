import { useRef, type ReactNode } from "react";
import { Select } from "@base-ui/react/select";
import { Autocomplete } from "@base-ui/react/autocomplete";
import { IconCheck, IconChevronDown } from "@tabler/icons-react";
import "./dropdown.css";

type Option = {
  value: string;
  label: string;
  detail?: string;
  danger?: boolean;
};

// A native modal makes the rest of the document inert. Keep menus inside
// that top layer, outside the scrolling form or toolbar that opened them.
function useMenuContainer() {
  const container = useRef<HTMLElement | null>(null);
  function anchor(el: HTMLElement | null) {
    container.current = el?.closest("dialog, #app") ?? null;
  }
  return { container, anchor };
}

type Props = {
  label: string;
  options: Option[];
  value?: string;
  defaultValue?: string;
  name?: string;
  disabled?: boolean;
  onChange?: (value: string) => void;
  className?: string;
  title?: string;
  icon?: ReactNode;
  display?: string;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
};

export function Dropdown({
  label,
  options,
  value,
  defaultValue,
  name,
  disabled,
  onChange,
  className = "",
  title,
  icon,
  display,
  open,
  onOpenChange,
}: Props) {
  const { container, anchor } = useMenuContainer();
  const detailed = options.some((o) => o.detail);
  return (
    <Select.Root<string>
      items={options}
      value={value}
      defaultValue={defaultValue}
      name={name}
      disabled={disabled}
      modal={false}
      open={open}
      onOpenChange={onOpenChange}
      onValueChange={(v) => {
        if (v !== null) onChange?.(v);
      }}
    >
      <Select.Trigger
        ref={anchor}
        className={"dropdown " + className}
        aria-label={label}
        title={title}
        data-value={value}
      >
        {icon}
        <Select.Value className="clip">{display}</Select.Value>
        <IconChevronDown className="dropdownArrow" aria-hidden />
      </Select.Trigger>
      <Select.Portal container={container}>
        <Select.Positioner
          className="dropdownPosition"
          positionMethod="fixed"
          align="start"
          sideOffset={6}
          collisionPadding={10}
          alignItemWithTrigger={false}
        >
          <Select.Popup
            className={"dropdownPanel" + (detailed ? " detailed" : "")}
            aria-label={label}
          >
            {detailed && <div className="dropdownHeading">{label}</div>}
            <Select.List className="dropdownList">
              {options.map((o) => (
                <Select.Item
                  key={o.value}
                  value={o.value}
                  label={o.label}
                  className={"dropdownRow" + (o.danger ? " risky" : "")}
                >
                  <span>
                    <Select.ItemText>{o.label}</Select.ItemText>
                    {o.detail && <small>{o.detail}</small>}
                  </span>
                  <Select.ItemIndicator>
                    <IconCheck aria-hidden />
                  </Select.ItemIndicator>
                </Select.Item>
              ))}
            </Select.List>
          </Select.Popup>
        </Select.Positioner>
      </Select.Portal>
    </Select.Root>
  );
}

// Branch names may not be in GitHub's first page. Allow free text as well.
export function EditableDropdown({
  value,
  options,
  onChange,
}: {
  value: string;
  options: string[];
  onChange: (value: string) => void;
}) {
  const { container, anchor } = useMenuContainer();
  return (
    <Autocomplete.Root items={options} value={value} onValueChange={onChange}>
      <Autocomplete.Input ref={anchor} required autoComplete="off" />
      <Autocomplete.Portal container={container}>
        <Autocomplete.Positioner
          className="dropdownPosition"
          positionMethod="fixed"
          align="start"
          sideOffset={6}
          collisionPadding={10}
        >
          <Autocomplete.Popup className="dropdownPanel">
            <Autocomplete.List className="dropdownList">
              {(name: string) => (
                <Autocomplete.Item
                  key={name}
                  value={name}
                  className="dropdownRow"
                >
                  {name}
                </Autocomplete.Item>
              )}
            </Autocomplete.List>
          </Autocomplete.Popup>
        </Autocomplete.Positioner>
      </Autocomplete.Portal>
    </Autocomplete.Root>
  );
}
