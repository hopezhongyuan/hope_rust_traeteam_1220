-- 03 订单支付成功后的可重试副作用任务（10 营销入账 / 04 佣金快照）。
-- 与「订单置已支付 + 库存扣减」在同一事务内写入，提交后立即尝试执行；
-- 失败由定时任务按退避重试，直到成功，确保支付成功副作用最终一致且可观测。
CREATE TABLE order_side_effect_task (
    id BIGSERIAL PRIMARY KEY,
    order_id BIGINT NOT NULL REFERENCES orders(id),
    order_no VARCHAR(32) NOT NULL,
    task_type VARCHAR(32) NOT NULL CHECK (task_type IN ('marketing_paid', 'commission_snapshot')),
    status VARCHAR(16) NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'completed')),
    attempts INT NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    next_retry_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_error VARCHAR(500),
    payload JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at TIMESTAMPTZ,
    CONSTRAINT uk_order_side_effect_task UNIQUE (order_no, task_type)
);

CREATE INDEX idx_order_side_effect_task_due
    ON order_side_effect_task (status, next_retry_at, id);
