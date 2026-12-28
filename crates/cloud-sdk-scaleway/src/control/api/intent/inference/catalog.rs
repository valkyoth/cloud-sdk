use super::*;
use api::{
    ListNodeTypesResponse, Model, ModelSupportInfo, ModelSupportedNode,
    ModelSupportedQuantization as Quantization, NodeType,
};

pub(super) fn nodes(s: Subject<'_>, data: &Value) -> Result<()> {
    for row in page(s, data, "node_types", Some("name"))? {
        regional(row)?;
        row.required("name")?.with_text(token)??;
        let disabled = row.required("disabled")?.boolean()?;
        if disabled {
            exact(matches!(
                s.query("include_disabled_types"),
                Some(Part::Bool(true))
            ))?;
        }
        row.required("beta")?;
        valid(row.required("stock_status")?.with_text(|v| {
            matches!(
                v,
                "unknown_stock" | "low_stock" | "out_of_stock" | "available"
            )
        })?)?;
        for key in ["memory", "vcpus", "gpus", "vram"] {
            if let Some(size) = row.get(key)? {
                valid(validation::unsigned(size)? > 0)?;
            }
        }
        if let Some(description) = row.get("description")? {
            description.with_text(|v| bound(v.len(), 16_384))??;
        }
    }
    Ok(())
}

pub(super) fn support(nodes: &[Value]) -> Result<()> {
    unique(nodes, Some("node_type_name"), 128)?;
    for node in nodes {
        node.required("node_type_name")?.with_text(token)??;
        let options = node.required("quantizations")?.array()?;
        bound(options.len(), 32)?;
        for (i, option) in options.iter().enumerate() {
            let bits = option.required("quantization_bits")?.unsigned()?;
            valid(bits > 0)?;
            for other in options.iter().take(i) {
                if bits == other.required("quantization_bits")?.unsigned()? {
                    return Err(ContractError::Duplicate);
                }
            }
            let context = option.required("max_context_size")?.unsigned()?;
            let allowed = option.required("allowed")?.boolean()?;
            valid(context > 0 || !allowed)?;
        }
    }
    Ok(())
}

pub(super) fn offer(plan: Capacity<'_>, additional: bool) -> Result<()> {
    let offers = plan
        .offers
        .data()?
        .get(ListNodeTypesResponse::NODE_TYPES)?
        .required()?;
    for offer in offers.iter() {
        let node = offer?;
        if node
            .get(NodeType::NAME)?
            .required()?
            .inspect(|v| v == plan.node_type)?
        {
            same(node.get(NodeType::REGION)?.required()?, "fr-par")?;
            consent(!node.get(NodeType::BETA)?.required()? || plan.allow_beta)?;
            if additional {
                consent(!node.get(NodeType::DISABLED)?.required()?)?;
                let stock = node.get(NodeType::STOCK_STATUS)?.required()?;
                consent(
                    stock.inspect(|x| {
                        x == "available" || x == "low_stock" && plan.allow_low_stock
                    })?,
                )?;
            }
            return Ok(());
        }
    }
    Err(ContractError::Scope)
}

pub(super) fn supports(model: &View<'_, Model>, node_type: &str, bits: u32) -> Result<()> {
    let mut matched = false;
    for group in model.get(Model::NODES_SUPPORT)?.required()?.iter() {
        for node in group?.get(ModelSupportInfo::NODES)?.required()?.iter() {
            let node = node?;
            let name = node.get(ModelSupportedNode::NODE_TYPE_NAME)?.required()?;
            if !name.inspect(|v| v == node_type)? {
                continue;
            }
            let options = node.get(ModelSupportedNode::QUANTIZATIONS)?.required()?;
            for option in options.iter() {
                let option = option?;
                if option.get(Quantization::QUANTIZATION_BITS)?.required()? == bits {
                    if matched {
                        return Err(ContractError::Duplicate);
                    }
                    consent(option.get(Quantization::ALLOWED)?.required()?)?;
                    valid(option.get(Quantization::MAX_CONTEXT_SIZE)?.required()? > 0)?;
                    matched = true;
                }
            }
        }
    }
    matched.then_some(()).ok_or(ContractError::Combination)
}
