//! 按属性合并声明，供主题加载和编辑器预览共用。绘制只读取已解析的值。
//! 同一路径后写优先，路径之间先取状态，再取组件，最后取全局。
//! 未命中时保留 `None`，宿主可根据实际布局选择默认值。

mod components;
#[cfg(test)]
mod tests;

pub use components::*;

/// 声明所在的层。覆盖层编号按应用顺序从零开始。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// 基础主题。
    Theme,
    /// 当前明暗变体。
    Variant,
    /// 已选预设。
    Preset,
    /// 按顺序应用的样式覆盖层。
    Overlay(usize),
    /// 用户修改。
    User,
}

/// 有效值的声明范围和来源层。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// 全局角色。
    Global(Layer),
    /// 组件常态。
    Component(Layer),
    /// 组件状态。
    State(Layer),
}

/// 声明的有效值。保留来源，避免编辑时把继承值写回局部声明。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved<T> {
    /// 解析结果。
    pub value: T,
    /// 命中的声明。
    pub source: Source,
}

/// 一次解析的输入。清除覆盖只需删除对应层的声明，再重新解析。
pub struct Layers<'a, T> {
    /// 基础主题。
    pub theme: &'a T,
    /// 当前明暗变体。
    pub variant: Option<&'a T>,
    /// 已选预设。
    pub preset: Option<&'a T>,
    /// 按应用顺序排列的样式覆盖层。
    pub overlays: &'a [T],
    /// 用户修改。
    pub user: Option<&'a T>,
}

impl<'a, T> Layers<'a, T> {
    /// 从没有额外覆盖的主题开始。
    pub fn new(theme: &'a T) -> Self {
        Self {
            theme,
            variant: None,
            preset: None,
            overlays: &[],
            user: None,
        }
    }

    fn ordered(&self) -> impl DoubleEndedIterator<Item = (Layer, &T)> {
        std::iter::once((Layer::Theme, self.theme))
            .chain(self.variant.map(|v| (Layer::Variant, v)))
            .chain(self.preset.map(|p| (Layer::Preset, p)))
            .chain(
                self.overlays
                    .iter()
                    .enumerate()
                    .map(|(i, o)| (Layer::Overlay(i), o)),
            )
            .chain(self.user.map(|u| (Layer::User, u)))
    }

    fn lookup<V>(
        &self,
        source: fn(Layer) -> Source,
        read: impl Fn(&T) -> Option<V>,
    ) -> Option<Resolved<V>> {
        self.ordered().rev().find_map(|(layer, input)| {
            read(input).map(|value| Resolved {
                value,
                source: source(layer),
            })
        })
    }

    // 每条路径各自在层间查找。后层的全局值不能盖过前层的局部值。
    fn property<G, V: From<G>>(
        &self,
        global: Option<Resolved<G>>,
        component: fn(&T) -> Option<V>,
        state: Option<fn(&T) -> Option<V>>,
    ) -> Option<Resolved<V>> {
        state
            .and_then(|read| self.lookup(Source::State, read))
            .or_else(|| self.lookup(Source::Component, component))
            .or_else(|| {
                global.map(|r| Resolved {
                    value: V::from(r.value),
                    source: r.source,
                })
            })
    }
}
